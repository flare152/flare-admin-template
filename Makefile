.PHONY: help setup dev web check test fmt generate generate-write test-codegen
help:
	@echo "setup / dev / web: local application"
	@echo "generate SPEC=examples/modules/article.json: preview a module"
	@echo "generate-write SPEC=examples/modules/article.json: generate (no role grants)"
	@echo "fmt / check / test / test-codegen: quality gates"

fmt:
	cargo fmt --all
	cd frontend/admin && npm run format
generate:
	cargo run -p flare-codegen -- --spec "$(SPEC)"
generate-write:
	cargo run -p flare-codegen -- --spec "$(SPEC)" --write
test-codegen:
	cargo test -p flare-codegen --locked
	python3 scripts/test-generated-module.py
	cargo build --locked --bin admin-api

setup:
	python3 scripts/setup.py
dev:
	cargo run --bin admin-api
web:
	cd frontend/admin && npm run dev
check:
	python3 scripts/check-i18n.py
	cargo test -p flare-codegen --locked
	python3 scripts/check-architecture.py
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cd frontend/admin && npm run format:check && npm run test:i18n && npm run build
test:
	cargo test --workspace --locked
	cargo build --locked --bin admin-api
	python3 scripts/smoke.py

.PHONY: check-i18n
check-i18n:
	python3 scripts/check-i18n.py
