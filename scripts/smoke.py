#!/usr/bin/env python3
"""End-to-end contract tests against an isolated PostgreSQL database.
Needs psql/createdb/dropdb and target/debug/admin-api. No application database is reused.
PGHOST, PGPORT, PGUSER and PGPASSWORD follow libpq conventions.
"""
import json, os, pathlib, secrets, socket, subprocess, time, urllib.request, urllib.error
ROOT=pathlib.Path(__file__).resolve().parents[1]
db="flare_test_"+secrets.token_hex(5)
password=secrets.token_urlsafe(20)
sock=socket.socket();sock.bind(("127.0.0.1",0));port=sock.getsockname()[1];sock.close()
host=os.getenv("PGHOST","localhost");pgport=os.getenv("PGPORT","5432")
user=os.getenv("PGUSER",os.getenv("USER","postgres"))
from urllib.parse import quote
credential=quote(user)+((":"+quote(os.environ["PGPASSWORD"])) if os.getenv("PGPASSWORD") else "")
env={**os.environ,"DATABASE_URL":f"postgresql://{credential}@{host}:{pgport}/{db}","JWT_SECRET":secrets.token_hex(32),"BOOTSTRAP_PASSWORD":password,"BIND_ADDRESS":f"127.0.0.1:{port}","RUST_LOG":"warn","APP_MODE":"multi","APP_ENTRY_HOSTS":"localhost,127.0.0.1","APP_DEFAULT_TENANT":"default"}
proc=None
second=None
checks=0
def call(method,path,body=None,token=None,status=200,headers=None,envelope=False):
    global checks
    h={"Content-Type":"application/json",**(headers or {})}
    if token:h["Authorization"]="Bearer "+token
    req=urllib.request.Request(f"http://127.0.0.1:{port}"+path,data=json.dumps(body).encode() if body is not None else None,headers=h,method=method)
    try:
        with urllib.request.urlopen(req,timeout=10) as r:code=r.status;raw=r.read();response_headers=r.headers
    except urllib.error.HTTPError as e:code=e.code;raw=e.read();response_headers=e.headers
    assert response_headers.get("Content-Language") == ("en-US" if h.get("Accept-Language","").startswith("en") else "zh-CN")
    assert "accept-language" in response_headers.get("Vary","").lower()
    assert code==status,(method,path,code,raw.decode())
    checks+=1
    data=json.loads(raw) if raw else {}
    if code==200 and "code" in data:assert data["code"]==200,data
    return data if envelope else data.get("data",data)
def login(name,tenant=None):
    return call("POST","/api/v1/admin/rbac/auth/login",{"username":name,"password":password},headers={"Host":"b.example.test"} if tenant=="tenant_b" else None)["access_token"]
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
    failure=call("POST",base+"/rbac/auth/login",{"username":"admin","password":"incorrect-test-password"},status=401,headers={"Accept-Language":"en-US"},envelope=True)
    assert failure["error"]["business_code"]=="error.auth.failed"
    assert failure["message"]=="Incorrect account or password."
    call("GET",base+"/system/dictionaries",status=401)
    assert call("GET",base+"/system/dictionaries?page=1&page_size=20&keyword=&uncategorized=false",token=admin)["total"]==1
    dictionary={"code":"order_status","name":"订单状态","name_i18n":{"en-US":"Order status"},"description":"订单处理流程","description_i18n":{"en-US":"Order processing workflow","ja-JP":"注文処理"},"is_active":True,"items":[{"label":"待处理","label_i18n":{"en-US":"Pending"},"value":"pending","sort_order":0,"is_active":True}]}
    d=call("POST",base+"/system/dictionaries",dictionary,admin)
    call("POST",base+"/system/dictionaries",dictionary,admin,status=409)
    got=call("GET",base+"/system/dictionaries/by-code/order_status",token=admin)
    assert got["items"][0]["value"]=="pending"
    tid=call("POST",base+"/rbac/tenants",{"code":"tenant_b","name":"租户 B","initial_admin":{"username":"admin","password":password,"display_name":"B 管理员"}},platform)["id"]
    call("PUT",base+"/system/domains",[{"hostname":"b.example.test","tenant_id":tid}],platform)
    other=login("admin","tenant_b")
    assert call("GET",base+"/me",token=other)["tenant_id"]==tid
    call("POST",base+"/rbac/auth/login",{"username":"admin","password":password,"platform":True},status=422)
    # Tenant superusers intentionally bypass role grants; use a role-less account for 403 tests.
    generated_definitions=sorted((ROOT/".flare/modules").glob("*.json"))
    # A role-less business user can read options but cannot administer dictionaries.
    subprocess.run(["psql","-d",db,"-v","ON_ERROR_STOP=1","-c","INSERT INTO flare_iam_employees(id,tenant_id,username,password_hash,display_name) SELECT nextval('sq_global_numeric_id')::text,tenant_id,'without_grants',password_hash,'无权限账号' FROM flare_iam_employees WHERE id='1000000000000000002'"],check=True,stdout=subprocess.DEVNULL)
    without_grants=login("without_grants")
    # Category CRUD, tenant boundaries, safe deletion, and business selector contract.
    category_path=base+"/system/dictionary-categories"
    option_path=base+"/system/dictionary-options/order_status"
    group={"code":"orders","name":"订单业务","name_i18n":{"en-US":"Orders"},"sort_order":2}
    cid=call("POST",category_path,group,admin)
    call("POST",category_path,group,admin,status=409)
    call("POST",category_path,{**group,"code":"bad/code"},admin,status=400)
    call("GET",category_path,status=401)
    call("GET",category_path,token=without_grants,status=403)
    call("POST",category_path,group,without_grants,status=403)
    call("PUT",category_path+"/"+cid,group,other,status=404)
    call("DELETE",category_path+"/"+cid,token=other,status=404)
    assert call("GET",category_path,token=other)==[]
    dictionary["category_id"]=cid
    dictionary["items"].append({"label":"隐藏","value":"hidden","is_active":False})
    call("PUT",base+"/system/dictionaries/"+d["id"],dictionary,admin)
    assert call("GET",category_path,token=admin)[0]["dictionary_count"]==1
    call("DELETE",category_path+"/"+cid,token=admin,status=409)
    assert call("GET",base+"/system/dictionaries?category_id="+cid,token=admin)["total"]==1
    assert call("GET",base+"/system/dictionaries?uncategorized=true",token=admin)["total"]==1
    call("GET",base+"/system/dictionaries?category_id="+cid+"&uncategorized=true",token=admin,status=400)
    call("POST",base+"/system/dictionaries",dictionary,other,status=400)
    call("GET",option_path,status=401)
    call("GET",option_path,token=other,status=404)
    call("GET",option_path,token=platform,status=400)
    assert call("GET",option_path,token=without_grants)==[{"label":"待处理","label_i18n":{"en-US":"Pending"},"value":"pending"}]
    assert call("GET",option_path,token=without_grants,headers={"Accept-Language":"en-GB"})[0]["label"]=="Pending"
    assert call("GET",option_path,token=without_grants,headers={"Accept-Language":"fr"})[0]["label"]=="待处理"
    assert got["name_i18n"]["en-US"]=="Order status"
    assert got["description_i18n"]==dictionary["description_i18n"]
    assert call("GET",category_path,token=admin)[0]["name_i18n"]==group["name_i18n"]
    translated_search=base+"/system/dictionaries?keyword="+quote("Order status")
    found=call("GET",translated_search,token=admin)
    assert found["total"]==1 and found["items"][0]["id"]==d["id"]
    assert call("GET",translated_search+"&category_id="+cid,token=admin)["total"]==1
    assert call("GET",translated_search+"&uncategorized=true",token=admin)["total"]==0
    assert call("GET",translated_search,token=other)["total"]==0
    for translations in [{"en-US":"x","en-us":"y"},{"en-US":"x"*1001}]:
        failure=call("PUT",base+"/system/dictionaries/"+d["id"],{**dictionary,"description_i18n":translations},admin,status=400,envelope=True)
        assert failure["error"]["business_code"]=="error.localization.invalid"
    other_dict={**dictionary,"category_id":None,"items":[{"label":"另一个租户","label_i18n":{"en-US":"Tenant B pending"},"value":"pending"}]}
    other_saved=call("POST",base+"/system/dictionaries",other_dict,other)
    assert call("GET",option_path,token=other,headers={"Accept-Language":"en-US"})[0]["label"]=="Tenant B pending"
    assert call("GET",option_path,token=admin,headers={"Accept-Language":"en-US"})[0]["label"]=="Pending"
    call("DELETE",base+"/system/dictionaries/"+other_saved["id"],token=other)
    fallback_dict={**dictionary,"items":[{**dictionary["items"][0],"label_i18n":{"en":"Awaiting review"}}]}
    call("PUT",base+"/system/dictionaries/"+d["id"],fallback_dict,admin)
    option=call("GET",option_path,token=without_grants,headers={"Accept-Language":"en-US"})[0]
    assert option["label"]=="Awaiting review" and option["value"]=="pending"
    call("PUT",base+"/system/dictionaries/"+d["id"],dictionary,admin)
    assert call("GET",base+"/system/dictionaries/"+d["id"],token=admin)["description_i18n"]==dictionary["description_i18n"]

    invalid_translation={**dictionary,"name_i18n":{"en-US":""}}
    failure=call("POST",base+"/system/dictionaries",invalid_translation,admin,status=400,headers={"Accept-Language":"en-US"},envelope=True)
    assert failure["error"]["message_key"]=="error.localization.invalid"
    assert failure["message"].startswith("Invalid translations")
    denied=call("GET",option_path,status=401,headers={"Accept-Language":"en-US"},envelope=True)
    assert denied["message"].isascii() and denied["error"]["message_key"].startswith("error.")
    call("PUT",base+"/system/dictionaries/"+d["id"],{**dictionary,"is_active":False},admin)
    call("GET",option_path,token=without_grants,status=404)
    dictionary["category_id"]=None
    call("PUT",base+"/system/dictionaries/"+d["id"],dictionary,admin)
    call("PUT",category_path+"/"+cid,{**group,"name":"新名称"},admin)
    assert call("GET",category_path,token=admin)[0]["name"]=="新名称"
    call("DELETE",category_path+"/"+cid,token=admin)
    assert call("GET",category_path,token=admin)==[]
    assert any(n["label"]=="系统管理" and any(c["route_name"]=="dictionaries" for c in n.get("children",[])) for n in nav["menus"])
    # Every generated module participates in the same end-to-end contract suite.
    for definition_file in generated_definitions:
        definition=json.loads(definition_file.read_text());spec=definition["definition"]
        resource=spec["resource"];endpoint=base+"/system/"+resource
        body={"code":"generated_test","name":"Generated record",**{f["name"]:{"string":"测试内容","integer":7,"boolean":True}[f["type"]] for f in spec["fields"]}}
        if spec["name"] == "asset":
            failure=call("POST",endpoint,{**body,"quantity":-1},admin,status=400,headers={"Accept-Language":"en-US"},envelope=True)
            assert failure["error"]["business_code"]=="error.asset.quantity"
            assert failure["error"]["category"]=="validation" and failure["error"]["request_id"]
            assert failure["message"]=="Asset quantity cannot be negative."
        call("GET",endpoint,status=401)
        call("GET",endpoint,token=without_grants,status=403)
        call("POST",endpoint,body,without_grants,status=403)
        invalid=call("POST",endpoint,{**body,"name":""},admin,status=400,headers={"Accept-Language":"en-US"},envelope=True)
        assert invalid["error"]["business_code"]=="error.validation.length"
        assert invalid["error"]["params"]=={"field":"name","min":"1","max":"128"}
        assert "name must contain" in invalid["message"]
        created=call("POST",endpoint,body,admin)
        assert isinstance(created["id"],str) and created["revision"]==1
        call("POST",endpoint,body,admin,status=409)
        invalid={**body,"code":"../bad"};call("POST",endpoint,invalid,admin,status=400)
        call("GET",endpoint+"/"+created["id"],token=other,status=404)
        call("PUT",endpoint+"/"+created["id"],{"input":body,"revision":1},other,status=404)
        call("DELETE",endpoint+"/"+created["id"]+"?revision=1",token=other,status=404)
        assert call("GET",endpoint,token=other)["total"]==0
        updated=call("PUT",endpoint+"/"+created["id"],{"input":{**body,"name":"Updated"},"revision":1},admin)
        assert updated["revision"]==2 and updated["name"]=="Updated"
        call("PUT",endpoint+"/"+created["id"],{"input":body,"revision":1},admin,status=409)
        call("DELETE",endpoint+"/"+created["id"]+"?revision=1",token=admin,status=409)
        assert call("GET",endpoint+"?keyword=generated_test",token=admin)["total"]==1
        assert call("GET",endpoint+"?keyword=%25",token=admin)["total"]==0
        call("DELETE",endpoint+"/"+created["id"]+"?revision=2",token=admin)
        call("GET",endpoint+"/"+created["id"],token=admin,status=404)
    # Configuration inheritance, domain isolation and one-time captcha enforcement.
    settings_path=base+"/system/settings"
    snapshot=call("GET",settings_path,token=admin)["snapshot"]
    call("GET",settings_path+"?tenant_id="+tid,token=admin,status=403)
    call("GET",base+"/auth/options",headers={"Host":"unknown.example.test"},status=404)
    call("POST",base+"/rbac/auth/login",{"username":"admin","password":password,"tenant_code":"default"},status=422)
    call("GET",base+"/me",token=admin,headers={"Host":"b.example.test"},status=403)
    call("POST",base+"/rbac/auth/login",{"username":"superAdmin","password":password},headers={"Host":"b.example.test"},status=401)
    global_before=call("GET",settings_path,token=platform)["snapshot"]
    global_after=call("PUT",settings_path,{"overrides":{"captcha_enabled":True,"site_name":"Global Flare"},"revision":global_before["revision"]},platform)["snapshot"]
    call("PUT",settings_path,{"overrides":{},"revision":global_before["revision"]},platform,status=409)
    assert call("GET",base+"/auth/options")["settings"]["captcha_enabled"]
    call("POST",base+"/rbac/auth/login",{"username":"admin","password":password},status=400)
    b=call("GET",settings_path,token=other)["snapshot"]
    b=call("PUT",settings_path,{"overrides":{"captcha_enabled":False,"site_name":"Tenant B","login_title_i18n":{"en-US":"Tenant B login"}},"revision":b["revision"]},other)["snapshot"]
    assert b['effective']['login_title_i18n']['en-US']=='Tenant B login'
    assert call('GET',base+'/auth/options',headers={'Host':'b.example.test','Accept-Language':'en-US'})['settings']['login_title_i18n']['en-US']=='Tenant B login'
    assert call('GET',settings_path,token=admin)['snapshot']['effective']['login_title_i18n'].get('en-US')!='Tenant B login'

    assert not call("GET",base+"/auth/options",headers={"Host":"b.example.test"})["settings"]["captcha_enabled"]
    login("admin","tenant_b")
    challenge=call("POST",base+"/auth/captcha",{})
    import base64,hmac,hashlib
    assert base64.b64decode(challenge["image"].split(",")[1]).startswith(b"\x89PNG")
    assert set(challenge)=={"id","image","expires_in"}
    # Deterministic fixture in the disposable DB; never a production answer endpoint.
    def fixture(scope="1000000000000000001",expired=False):
        cid=secrets.token_hex(24);answer="48279"
        payload=b"".join(len(v.encode()).to_bytes(8,"big")+v.encode() for v in [scope,cid,answer])
        digest=hmac.new(env["JWT_SECRET"].encode(),payload,hashlib.sha256).hexdigest()
        sql=f"INSERT INTO flare_captcha_challenges VALUES ('{cid}','{scope}',decode('{digest}','hex'),ms_now()+{(-1 if expired else 120000)})"
        subprocess.run(["psql","-d",db,"-v","ON_ERROR_STOP=1","-c",sql],check=True,stdout=subprocess.DEVNULL)
        return {"username":"admin","password":password,"captcha_id":cid,"captcha_answer":answer}
    body=fixture();call("POST",base+"/rbac/auth/login",{**body,"captcha_answer":"00000"},status=400)
    call("POST",base+"/rbac/auth/login",body,status=400)
    call("POST",base+"/rbac/auth/login",fixture(expired=True),status=400)
    call("POST",base+"/rbac/auth/login",fixture(tid),status=400)
    body=fixture();call("POST",base+"/rbac/auth/login",body)
    platform_body=fixture();platform_body["username"]="superAdmin"
    call("POST",base+"/rbac/auth/login",platform_body)
    call("POST",base+"/rbac/auth/login",{"username":"superAdmin","password":password},status=400)
    call("POST",base+"/rbac/auth/login",body,status=400)
    call("PUT",settings_path,{"overrides":global_before["overrides"],"revision":global_after["revision"]},platform)
    assert not call("GET",base+"/auth/options")["settings"]["captcha_enabled"]
    assert call("GET",base+"/system/dictionaries",token=other)["total"]==0
    call("GET",base+"/system/dictionaries/"+d["id"],token=other,status=404)
    call("PUT",base+"/system/dictionaries/"+d["id"],dictionary,other,status=404)
    call("DELETE",base+"/system/dictionaries/"+d["id"],token=other,status=404)
    # Real multipart bytes, transactional metadata/blob lifecycle and tenant isolation.
    def file_request(method,path,data=None,token=admin,content_type=None,status=200):
        global checks
        headers={"Authorization":"Bearer "+token}
        if content_type:headers["Content-Type"]=content_type
        req=urllib.request.Request(f"http://127.0.0.1:{port}"+base+path,data=data,headers=headers,method=method)
        try:
            with urllib.request.urlopen(req,timeout=20) as response:code=response.status;raw=response.read();out_headers=response.headers
        except urllib.error.HTTPError as e:code=e.code;raw=e.read();out_headers=e.headers
        assert code==status,(method,path,code,raw[:500]);checks+=1
        return raw,out_headers
    def upload_file(name,content,status=200):
        boundary="flare-smoke-boundary"
        data=(f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="{name}"\r\nContent-Type: application/octet-stream\r\n\r\n').encode()+content+(f'\r\n--{boundary}--\r\n').encode()
        return file_request("POST","/system/files",data,content_type="multipart/form-data; boundary="+boundary,status=status)[0]
    blob=b"Flare test file\n"*150000
    f=json.loads(upload_file("验收文件.txt",blob))["data"]
    import hashlib
    assert f["sha256"]==hashlib.sha256(blob).hexdigest() and f["size_bytes"]==len(blob)
    content,headers=file_request("GET","/system/files/"+f["id"]+"/download")
    assert content==blob and "attachment" in headers["Content-Disposition"] and headers["X-Content-Type-Options"]=="nosniff"
    assert call("GET",base+"/system/files",token=other)["total"]==0
    file_request("GET","/system/files/"+f["id"]+"/download",token=other,status=404)
    call("PUT",base+"/system/files/"+f["id"],{"name":"renamed.txt"},other,status=404)
    call("DELETE",base+"/system/files/"+f["id"],token=other,status=404)
    call("PUT",base+"/system/files/"+f["id"],{"name":"../unsafe"},admin,status=400)
    renamed=call("PUT",base+"/system/files/"+f["id"],{"name":"重命名.txt"},admin)
    assert renamed["name"]=="重命名.txt"
    upload_file("empty.txt",b"",400)
    upload_file("large.bin",b"x"*(10*1024*1024+1),400)
    call("DELETE",base+"/system/files/"+f["id"],token=admin)
    file_request("GET","/system/files/"+f["id"]+"/download",status=404)
    orphan_count=subprocess.check_output(["psql","-d",db,"-tAc","SELECT count(*) FROM flare_file_contents"],text=True).strip()
    assert orphan_count=="0"
    # Tenant headers cannot override signed identity.
    assert call("GET",base+"/system/dictionaries",token=other,headers={"X-Tenant-Id":"1000000000000000001"})["total"]==0
    call("POST",base+"/rbac/tenants",{"code":"forbidden","name":"拒绝"},admin,status=403)
    call("GET",base+"/rbac/employees?tenant_id="+tid,token=admin,status=403)
    # Live policy removal closes access without restarting the API.
    subprocess.run(["psql","-d",db,"-v","ON_ERROR_STOP=1","-c","DELETE FROM flare_iam_http_route_policies WHERE path_pattern='/api/v1/admin/system/overview'"],check=True,stdout=subprocess.DEVNULL)
    call("GET",base+"/system/overview",token=admin,status=403)
    job=call("POST",base+"/system/jobs",{"name":"统计测试","handler":"dictionary.statistics","cron":"0 */5 * * * *","enabled":False,"params":{}},admin)
    call("POST",base+"/system/jobs",{"name":"无效","handler":"shell.exec","cron":"bad","params":{}},admin,status=400)
    call("POST",base+"/system/jobs/"+job["id"]+"/run",{},other,status=404)
    call("DELETE",base+"/system/jobs/"+job["id"],token=other,status=404)
    call("PUT",base+"/system/jobs/"+job["id"],{"name":"不可越权","handler":"system.heartbeat","cron":"0 */5 * * * *","params":{}},other,status=404)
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
    logs=call("GET",base+"/system/operation-logs?status=409",token=admin)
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
    call("PUT",base+"/me",{"display_name":"新名称","password":" "+password+"x "},admin)
    call("GET",base+"/me",token=admin,status=401)
    # Password bytes are preserved consistently by profile updates and login.
    space_token=call("POST",base+"/rbac/auth/login",{"username":"admin","password":" "+password+"x "})["access_token"]
    call("GET",base+"/me",token=space_token)
    # The same repository can run as a single application, without platform access.
    second.terminate();second.wait(timeout=10)
    second=subprocess.Popen([str(ROOT/"target/debug/admin-api")],cwd=ROOT,env={**env,"BIND_ADDRESS":f"127.0.0.1:{port2}","APP_MODE":"single"},stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    for _ in range(100):
        try:urllib.request.urlopen(f"http://127.0.0.1:{port2}/health",timeout=.2);break
        except OSError:time.sleep(.1)
    else:raise RuntimeError("Single application failed to start")
    original_port=port;port=port2
    options=call("GET",base+"/auth/options")
    assert options["mode"]=="single" and "platform_available" not in options
    call("GET",base+"/me",token=other,status=403)
    call("GET",base+"/me",token=platform,status=403)
    call("GET",base+"/rbac/tenants",token=space_token,status=403)
    call("GET",base+"/auth/options",headers={"Host":"b.example.test"},status=404)
    call("POST",base+"/rbac/auth/login",{"username":"superAdmin","password":password},status=401)
    single=call("POST",base+"/rbac/auth/login",{"username":"admin","password":" "+password+"x "})["access_token"]
    assert call("GET",base+"/me",token=single)["app_mode"]=="single"
    port=original_port
    # Tenant disable also invalidates existing access.
    call("PUT",base+"/rbac/tenants/"+tid,{"code":"tenant_b","name":"租户 B","is_active":False},platform)
    call("GET",base+"/me",token=other,status=401)
    call("PUT",base+"/rbac/tenants/1000000000000000001",{"code":"default","name":"默认租户","is_active":False},platform)
    login("superAdmin")
    call("POST",base+"/rbac/auth/login",{"username":"admin","password":" "+password+"x "},status=401)
    print(f"PASS: {checks} HTTP checks; tenant isolation, dictionaries, scheduler, files, audit, live RBAC and session revocation")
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
