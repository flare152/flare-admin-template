#!/usr/bin/env python3
"""End-to-end contract tests against an isolated PostgreSQL database.
Needs psql/createdb/dropdb and target/debug/admin-api. No application database is reused.
PGHOST, PGPORT, PGUSER and PGPASSWORD follow libpq conventions.
"""
import json, os, pathlib, secrets, socket, subprocess, time, urllib.request, urllib.error
ROOT=pathlib.Path(__file__).resolve().parents[1]
db="xiaozhou_test_"+secrets.token_hex(5)
password=secrets.token_urlsafe(20)
sock=socket.socket();sock.bind(("127.0.0.1",0));port=sock.getsockname()[1];sock.close()
host=os.getenv("PGHOST","localhost");pgport=os.getenv("PGPORT","5432")
user=os.getenv("PGUSER",os.getenv("USER","postgres"))
from urllib.parse import quote
credential=quote(user)+((":"+quote(os.environ["PGPASSWORD"])) if os.getenv("PGPASSWORD") else "")
env={**os.environ,"DATABASE_URL":f"postgresql://{credential}@{host}:{pgport}/{db}","JWT_SECRET":secrets.token_hex(32),"BOOTSTRAP_PASSWORD":password,"BIND_ADDRESS":f"127.0.0.1:{port}","RUST_LOG":"warn"}
proc=None
second=None
checks=0
def call(method,path,body=None,token=None,status=200,headers=None):
    global checks
    h={"Content-Type":"application/json",**(headers or {})}
    if token:h["Authorization"]="Bearer "+token
    req=urllib.request.Request(f"http://127.0.0.1:{port}"+path,data=json.dumps(body).encode() if body is not None else None,headers=h,method=method)
    try:
        with urllib.request.urlopen(req,timeout=10) as r:code=r.status;raw=r.read()
    except urllib.error.HTTPError as e:code=e.code;raw=e.read()
    assert code==status,(method,path,code,raw.decode())
    checks+=1
    data=json.loads(raw) if raw else {}
    if code==200 and "code" in data:assert data["code"]==200,data
    return data.get("data",data)
def login(name,tenant=None):
    return call("POST","/api/v1/admin/rbac/auth/login",{"username":name,"password":password,"tenant_code":tenant})["access_token"]
base="/api/v1/admin"
try:
    subprocess.run(["createdb",db],check=True)
    log=ROOT/".local";log.mkdir(exist_ok=True)
    with (log/"smoke.log").open("w") as output:
        proc=subprocess.Popen([str(ROOT/"target/debug/admin-api")],cwd=ROOT,env=env,stdout=output,stderr=output)
    for _ in range(200):
        if proc.poll() is not None:raise RuntimeError((log/"smoke.log").read_text())
        try:urllib.request.urlopen(f"http://127.0.0.1:{port}/health",timeout=.2);break
        except OSError:time.sleep(.1)
    else:raise RuntimeError("API startup timed out")
    admin=login("admin","default");platform=login("superAdmin")
    nav=call("GET",base+"/me/navigation",token=admin)
    assert "admin:dictionaries" in nav["permission_codes"]
    call("GET",base+"/system/dictionaries",status=401)
    dictionary={"code":"order_status","name":"订单状态","description":"smoke","is_active":True,"items":[{"label":"待处理","value":"pending","sort_order":0,"is_active":True}]}
    d=call("POST",base+"/system/dictionaries",dictionary,admin)
    call("POST",base+"/system/dictionaries",dictionary,admin,status=409)
    got=call("GET",base+"/system/dictionaries/by-code/order_status",token=admin)
    assert got["items"][0]["value"]=="pending"
    tid=call("POST",base+"/rbac/tenants",{"code":"tenant_b","name":"租户 B","initial_admin":{"username":"owner","password":password,"display_name":"B 管理员"}},platform)["id"]
    other=login("owner","tenant_b")
    assert call("GET",base+"/system/dictionaries",token=other)["total"]==0
    call("GET",base+"/system/dictionaries/"+d["id"],token=other,status=404)
    call("PUT",base+"/system/dictionaries/"+d["id"],dictionary,other,status=404)
    call("DELETE",base+"/system/dictionaries/"+d["id"],token=other,status=404)
    # Tenant headers cannot override signed identity.
    assert call("GET",base+"/system/dictionaries",token=other,headers={"X-Tenant-Id":"1000000000000000001"})["total"]==0
    call("POST",base+"/rbac/tenants",{"code":"forbidden","name":"拒绝"},admin,status=403)
    call("GET",base+"/rbac/employees?tenant_id="+tid,token=admin,status=403)
    # Live policy removal closes access without restarting the API.
    subprocess.run(["psql","-d",db,"-v","ON_ERROR_STOP=1","-c","DELETE FROM iam_http_route_policies WHERE path_pattern='/api/v1/admin/system/overview'"],check=True,stdout=subprocess.DEVNULL)
    call("GET",base+"/system/overview",token=admin,status=403)
    job=call("POST",base+"/system/jobs",{"name":"统计测试","handler":"dictionary.statistics","cron":"0 */5 * * * *","enabled":False,"params":{}},admin)
    call("POST",base+"/system/jobs",{"name":"无效","handler":"shell.exec","cron":"bad","params":{}},admin,status=400)
    # A second independent API/worker shares the same database.
    sock2=socket.socket();sock2.bind(("127.0.0.1",0));port2=sock2.getsockname()[1];sock2.close()
    second=subprocess.Popen([str(ROOT/"target/debug/admin-api")],cwd=ROOT,env={**env,"BIND_ADDRESS":f"127.0.0.1:{port2}"},stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(100):
        try:urllib.request.urlopen(f"http://127.0.0.1:{port2}/health",timeout=.2);break
        except OSError:time.sleep(.1)
    else:raise RuntimeError("Second worker failed to start")
    call("POST",base+"/system/jobs/"+job["id"]+"/run",{},admin)
    for _ in range(50):
        runs=call("GET",base+"/system/jobs/"+job["id"]+"/runs",token=admin)["items"]
        if runs and runs[0]["status"]=="success":break
        time.sleep(.2)
    assert runs and runs[0]["status"]=="success",runs
    assert runs[0]["output"]["dictionary_count"]==2
    time.sleep(1.2)
    assert call("GET",base+"/system/jobs/"+job["id"]+"/runs",token=admin)["total"]==1
    # Login is attributed to its actual tenant actor, not only anonymous traffic.
    attributed=call("GET",base+"/system/operation-logs?keyword=auth/login",token=admin)
    assert any(r["actor_name"]=="admin" and r["status"]==200 for r in attributed["items"])
    assert call("GET",base+"/system/jobs/"+job["id"]+"/runs",token=other)["total"]==0
    logs=call("GET",base+"/system/operation-logs",token=admin)
    assert any(r["status"]==409 for r in logs["items"]),logs
    assert password not in json.dumps(logs)
    # Revoke a role permission through the tenant pool and check immediately.
    perms=call("GET",base+"/rbac/tenants/"+tid+"/permissions",token=platform)
    call("PUT",base+"/rbac/tenants/"+tid+"/permissions",{"permission_codes":[p for p in perms if p!="admin:dictionaries:create"]},platform)
    call("POST",base+"/system/dictionaries",dictionary,other,status=403)
    refreshed=call("POST",base+"/rbac/auth/refresh",{},admin)["access_token"]
    assert refreshed!=admin
    call("GET",base+"/me",token=admin,status=401)
    call("GET",base+"/me",token=refreshed)
    call("POST",base+"/auth/logout",{},refreshed)
    call("GET",base+"/me",token=refreshed,status=401)
    admin=login("admin","default")
    call("PUT",base+"/me",{"display_name":"新名称","password":password+"x"},admin)
    call("GET",base+"/me",token=admin,status=401)
    # Tenant disable also invalidates existing access.
    call("PUT",base+"/rbac/tenants/"+tid,{"code":"tenant_b","name":"租户 B","is_active":False},platform)
    call("GET",base+"/me",token=other,status=401)
    print(f"PASS: {checks} HTTP checks; tenant isolation, dictionaries, scheduler, audit, live RBAC and session revocation")
finally:
    if second:
        second.terminate()
        try:second.wait(timeout=10)
        except subprocess.TimeoutExpired:second.kill();second.wait()
    if proc:
        proc.terminate()
        try:proc.wait(timeout=10)
        except subprocess.TimeoutExpired:proc.kill();proc.wait()
    subprocess.run(["dropdb","--if-exists",db],check=True)
