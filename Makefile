.PHONY: dev web check test
dev:
	cargo run --bin admin-api
web:
	cd frontend/admin && npm run dev
check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cd frontend/admin && npm run format:check && npm run build
test:
	cargo test --workspace
	cargo build --bin admin-api
	python3 scripts/smoke.py
