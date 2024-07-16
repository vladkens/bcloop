run:
	cargo build -r && ./target/release/bcloop

# -----------------------------------------------------------------------------

HOST=user@mele.local

define EXEC
	@# ssh -tt $(HOST) 'bash -c "export PATH="$$HOME/.cargo/bin:$$PATH"; cd ec; $(1)"'
	ssh -tt $(HOST) 'source ~/.profile; cd /data/bcloop; $(1)'
endef

deploy:
	@rsync -arc --delete-after --exclude 'target' ./ $(HOST):/data/bcloop
	$(call EXEC,cd /data/bcloop; cargo build -r; ./target/release/bcloop)

sync:
	@rsync -arc --exclude 'target' $(HOST):/data/bcloop/misc/ ./misc/
