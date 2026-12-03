#!/usr/bin/env python3
"""Runs create-project.py into a temporary directory and checks every project-specific spot."""
import importlib.util
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts/create-project.py"
spec = importlib.util.spec_from_file_location("create_project", SCRIPT)
create_project = importlib.util.module_from_spec(spec)
spec.loader.exec_module(create_project)

# Template defaults, read from their single spots so this file never repeats them.
PROJECT = (ROOT / "server/src/bootstrap/project.rs").read_text()
TITLE = re.search(r'^pub const SITE_NAME: &str = "(.*)";$', PROJECT, re.M).group(1)
TITLE_EN = re.search(r'^pub const SITE_NAME_EN: Option<&str> = Some\("(.*)"\);$', PROJECT, re.M).group(1)
DATABASE = re.search(r'^DATABASE = "(.*)"$', (ROOT / "scripts/setup.py").read_text(), re.M).group(1)
# Places that may keep the template's name because no end user of the generated product sees them:
# - CHANGELOG.md, README.md, docs/: the template's own history and developer documentation.
# - contracts/management/, scripts/management_contract.py: the management API's title, a developer
#   contract that create-project must leave byte-identical (test_contract_sources_untouched).
# - compose.yaml, deploy/postgres-init.sh: the compose-internal database and login names.
ALLOWED = ("CHANGELOG.md", "README.md", "docs/", "contracts/management/", "scripts/management_contract.py",
           "compose.yaml", "deploy/postgres-init.sh")


def run(*args):
    return subprocess.run([sys.executable, str(SCRIPT), *map(str, args)], capture_output=True, text=True)


class CreateProject(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.target = pathlib.Path(cls.temp.name) / "acme-desk"
        result = run(cls.target, "--title", 'Acme "工作台"', "--title-en", "Acme's Desk")
        assert result.returncode == 0, result.stderr

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def read(self, relative):
        return (self.target / relative).read_text()

    def test_values_land_in_every_spot(self):
        project = self.read("server/src/bootstrap/project.rs")
        self.assertIn('pub const SITE_NAME: &str = "Acme \\"工作台\\"";', project)
        self.assertIn('pub const SITE_NAME_EN: Option<&str> = Some("Acme\'s Desk");', project)
        config = self.read("frontend/admin/src/config.ts")
        self.assertIn("name: 'Acme \"工作台\"',", config)
        self.assertIn("subtitle: 'ACME-DESK',", config)
        self.assertIn("storagePrefix: 'acme_desk',", config)
        self.assertIn("<title>__APP_TITLE__</title>", self.read("frontend/admin/index.html"))
        self.assertIn("escapeHtml(appConfig.name)", self.read("frontend/admin/vite.config.ts"))
        self.assertEqual(self.read("compose.yaml").splitlines()[0], "name: acme-desk")
        self.assertIn('\nDATABASE = "acme_desk"\n', self.read("scripts/setup.py"))
        env = self.read(".env.example")
        self.assertIn("postgresql://acme_desk_api:change-me-api@localhost:5432/acme_desk\n", env)
        self.assertIn("postgresql://acme_desk_migrate:change-me-migrate@localhost:5432/acme_desk\n", env)
        self.assertTrue((self.target / ".git").is_dir())
        for excluded in ("target", "node_modules", ".local", ".env"):
            self.assertFalse(any(p.name == excluded for p in self.target.rglob(excluded)), excluded)

    def test_contract_sources_untouched(self):
        result = subprocess.run([sys.executable, "scripts/management_contract.py", "--check"],
                                cwd=self.target, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_no_template_defaults_left(self):
        patterns = [re.escape(TITLE), rf"\b{re.escape(TITLE_EN)}\b(?! Management)",
                    rf"\b{DATABASE}_(api|worker|reader|migrate)\b", rf"/{DATABASE}\b"]
        leftovers = []
        for path in self.target.rglob("*"):
            relative = path.relative_to(self.target).as_posix()
            if not path.is_file() or relative.startswith((".git/", *ALLOWED)):
                continue
            text = path.read_text(errors="ignore")
            leftovers += [f"{relative}: {p}" for p in patterns if re.search(p, text, re.I)]
        self.assertEqual(leftovers, [])

    def test_no_english_title_means_none(self):
        with tempfile.TemporaryDirectory() as temp:
            target = pathlib.Path(temp) / "solo-app"
            result = run(target, "--title", "单语后台")
            self.assertEqual(result.returncode, 0, result.stderr)
            project = (target / "server/src/bootstrap/project.rs").read_text()
            self.assertIn("pub const SITE_NAME_EN: Option<&str> = None;", project)

    def test_quotes_in_title_survive_chained_generation(self):
        with tempfile.TemporaryDirectory() as temp:
            first = pathlib.Path(temp) / "bob-desk"
            result = run(first, "--title", "Bob's Desk")
            self.assertEqual(result.returncode, 0, result.stderr)
            config = (first / "frontend/admin/src/config.ts").read_text()
            self.assertRegex(config, r"""  name: (\"Bob's Desk\"|'Bob\\'s Desk'),""")
            # The generated project's own copy must still find every spot, whatever prettier did.
            second = pathlib.Path(temp) / "next-desk"
            result = subprocess.run([sys.executable, str(first / "scripts/create-project.py"), str(second),
                                     "--title", 'Say "hi"'], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            config = (second / "frontend/admin/src/config.ts").read_text()
            self.assertIn("""  name: 'Say "hi"',""", config)
            self.assertIn("  subtitle: 'NEXT-DESK',", config)
            self.assertIn('SITE_NAME: &str = "Say \\"hi\\"";', (second / "server/src/bootstrap/project.rs").read_text())

    def test_failure_leaves_no_destination(self):
        with tempfile.TemporaryDirectory() as temp:
            target = pathlib.Path(temp) / "broken-app"
            original = create_project.spots
            create_project.spots = lambda *a: [("compose.yaml", r"no such line", "x")]
            try:
                with self.assertRaises(SystemExit):
                    create_project.main([str(target), "--title", "x"])
            finally:
                create_project.spots = original
            self.assertEqual(list(pathlib.Path(temp).iterdir()), [])

    def test_rejects_bad_input(self):
        with tempfile.TemporaryDirectory() as temp:
            for args in ([pathlib.Path(temp) / "Bad_Name", "--title", "x"],
                         [pathlib.Path(temp) / "ok-name", "--title", "a\tb"],
                         [pathlib.Path(temp) / "ok-name", "--title", "x" * 65],
                         [pathlib.Path(temp) / "trailing-", "--title", "x"],
                         [temp, "--title", "x"],
                         [ROOT / "inside-template", "--title", "x"]):
                self.assertNotEqual(run(*args).returncode, 0, args)
            self.assertFalse((ROOT / "inside-template").exists())

    def test_missing_spot_fails_loudly(self):
        with tempfile.TemporaryDirectory() as temp:
            (pathlib.Path(temp) / "compose.yaml").write_text("services: {}\n")
            with self.assertRaises(SystemExit) as raised:
                create_project.rewrite(pathlib.Path(temp), "compose.yaml", r"name: .*", "name: x")
            self.assertIn("found 0", str(raised.exception))


if __name__ == "__main__":
    unittest.main()
