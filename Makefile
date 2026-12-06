.PHONY: help setup dev web check test test-pg test-rustfs test-codegen fmt contract
help:
	@echo "setup / dev / web: local application"
	@echo "contract: regenerate the route snapshot, permission catalog and management contract"
	@echo "fmt / check / test / test-pg: quality gates (test-pg runs the ignored PostgreSQL tests)"
	@echo "test-rustfs: real RustFS and PostgreSQL Files storage contract"
	@echo "test-codegen: generate the example module into a template copy and run its gates (part of test)"

setup:
	python3 scripts/setup.py
dev:
	cargo run -p flare-admin -- --role=all
web:
	cd frontend/admin && npm run dev

fmt:
	cargo fmt --all
	cd frontend/admin && npm run format

contract:
	FLARE_UPDATE_SNAPSHOTS=1 cargo test --locked -p flare-admin --test permission_route_catalog
	python3 scripts/permissions_catalog.py --write
	python3 scripts/management_contract.py --write

check:
	python3 scripts/check-architecture.py
	python3 scripts/check-i18n.py
	python3 scripts/permissions_catalog.py --check
	python3 scripts/management_contract.py --check
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	cd frontend/admin && npm run format:check && npm run test:i18n && npm test && npm run build

test:
	python3 -m unittest discover -s scripts -p 'test_*.py'
	cargo test --locked --workspace
	python3 scripts/test-codegen.py
test-codegen:
	python3 scripts/test-codegen.py
test-pg:
	python3 scripts/test-pg.py

test-rustfs:
	bash scripts/test-rustfs.sh
