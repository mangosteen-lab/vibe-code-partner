.PHONY: run test

run:
	cargo run --release --locked

test:
	cargo test --locked
