.PHONY: prepare check test build update clean

LINT := uv run --script https://raw.githubusercontent.com/vladkens/lint/main/rust.py

prepare:
	cargo +nightly fmt
	$(LINT) fix
	cargo clippy --all-targets --fix --allow-dirty --allow-staged

check:
	cargo +nightly fmt --check
	cargo clippy --all-targets -- -D warnings
	$(LINT)

test:
	cargo test

build:
	cargo build --release
	ls -lh target/release/bcloop

update:
	cargo upgrade --incompatible
	cargo update

clean:
	cargo clean
