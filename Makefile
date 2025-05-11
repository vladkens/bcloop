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

# -----------------------------------------------------------------------------

HOST=user@mele.local

define EXEC
	@# ssh -tt $(HOST) 'bash -c "export PATH="$$HOME/.cargo/bin:$$PATH"; cd ec; $(1)"'
	ssh -tt $(HOST) 'source ~/.profile; cd /data/bcloop; $(1)'
endef

sync:
	@rsync -arc --delete-after --exclude 'target' ./ $(HOST):/data/bcloop

deploy: sync
	$(call EXEC,cd /data/bcloop; cargo run -r /data/volumes/btc/blocks)
