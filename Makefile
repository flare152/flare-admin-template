.PHONY: setup dev web check test
setup:
	python3 scripts/setup.py
dev:
	cargo run --bin admin-api
web:
	cd frontend/admin && npm run dev
check:
	python3 scripts/check-architecture.py
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	cd frontend/admin && npm run format:check && npm run build
test:
	cargo test --workspace --locked
	cargo build --locked --bin admin-api
	python3 scripts/smoke.py
