run:
	cargo build -r && ./target/release/bcloop

lint:
	cargo +nightly fix --allow-dirty --allow-staged
	cargo +nightly fmt

check:
	cargo +nightly fmt --check
	cargo clippy --workspace --all-targets --all-features -- -D warnings
	cargo check --workspace --release --locked

update:
	cargo upgrade -i
