#!/usr/bin/env python3
"""Copy this template into a clean, independently initialized Git repository."""
import argparse, os, pathlib, re, shutil, subprocess
parser=argparse.ArgumentParser()
parser.add_argument("destination",type=pathlib.Path)
parser.add_argument("--title",default="Flare 管理后台",help="User-facing application title")
parser.add_argument("--title-en",default=None,help="Optional English application title")
args=parser.parse_args()
if not args.title.strip() or len(args.title)>64 or any(ord(c)<32 for c in args.title):raise SystemExit("Title must contain 1–64 visible characters.")
if args.title_en is not None and (not args.title_en.strip() or len(args.title_en)>64 or any(ord(c)<32 for c in args.title_en)):raise SystemExit("English title must contain 1–64 visible characters.")
source=pathlib.Path(__file__).resolve().parents[1]
target=args.destination.expanduser().resolve()
name=target.name
if target.exists():raise SystemExit("Destination already exists; refusing to overwrite.")
if source in target.parents:raise SystemExit("Destination must be outside the template.")
if not re.fullmatch(r"[a-z][a-z0-9-]{2,62}",name):raise SystemExit("Use a lowercase kebab-case project directory name.")
excluded={".git",".idea","target","node_modules","dist",".local",".env",".DS_Store","__pycache__"}
shutil.copytree(source,target,ignore=lambda directory,names:[n for n in names if n in excluded or (n.startswith(".env.") and n!=".env.example")])
# Reusable crate and table namespaces stay flare_*. Only the consuming application is renamed.
for relative in ["Cargo.toml","Cargo.lock","frontend/admin/package.json","frontend/admin/package-lock.json"]:
    p=target/relative;s=p.read_text().replace('name = "flare-admin"',f'name = "{name}"').replace('"name": "flare-admin"',f'"name": "{name}"')
    p.write_text(s)
p=target/"src/main.rs";p.write_text(p.read_text().replace("use flare_admin::","use "+name.replace("-","_")+"::"))
import json
p=target/"frontend/admin/src/config.ts"
p.write_text("export const appConfig = "+json.dumps({"name":args.title,"subtitle":name.upper(),"storagePrefix":name.replace("-","_"),"homeRoute":"overview"},ensure_ascii=False,indent=2)+";\n")
p=target/"crates/flare-admin-settings/src/domain.rs"
settings_source=p.read_text().replace('site_name: "Flare 管理后台".into()', 'site_name: '+json.dumps(args.title,ensure_ascii=False)+'.into()')
if args.title_en is not None:
    settings_source=settings_source.replace('"Flare Admin".into()', json.dumps(args.title_en,ensure_ascii=False)+".into()")
elif args.title != "Flare 管理后台":
    settings_source=settings_source.replace('Translations::from([("en-US".into(), "Flare Admin".into())])', "Translations::new()")
p.write_text(settings_source)
p=target/"frontend/admin/index.html";p.write_text(p.read_text().replace("Flare 管理后台",args.title.replace("&","&amp;").replace("<","&lt;").replace(">","&gt;")))
p=target/"compose.yaml";p.write_text(p.read_text().replace("name: flare-admin","name: "+name))
# setup generates a project-specific local database, avoiding reuse of the template database.
p=target/"scripts/setup.py";p.write_text(p.read_text().replace("@localhost/flare_admin","@localhost/"+name.replace("-","_")))
formatter=source/"frontend/admin/node_modules/.bin/prettier"
if formatter.exists():
    subprocess.run([str(formatter),"--config",str(source/"frontend/admin/.prettierrc.json"),"--write",str(target/"frontend/admin/src/config.ts")],check=True,stdout=subprocess.DEVNULL)
subprocess.run(["git","init","-b","codex/main",str(target)],check=True,stdout=subprocess.DEVNULL)
print("Created",target)
print("Next: cd",target,"&& make setup")
