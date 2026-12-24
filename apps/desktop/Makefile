.PHONY: app run build format format-check lint test check

app:
	./macos/package.sh

run:
	cargo +stable run --locked

build:
	cargo +stable build --locked

format:
	cargo +stable fmt --all

format-check:
	cargo +stable fmt --all -- --check

lint:
	cargo +stable clippy --locked --all-targets -- -D warnings

test:
	cargo +stable test --locked

check: format-check lint test
