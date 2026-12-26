.PHONY: help run test build check
help: ## Show this list
	@grep -E '^[a-z]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/'
run: ## Start the app
	cargo run --release
test: ## Run the tests
	cargo test --lib
build: ## Build the small release version
	cargo build --release
check: ## Look for likely mistakes
	cargo clippy --all-targets -- -D warnings
