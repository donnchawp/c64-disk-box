.PHONY: help run test build check app install
APP = target/C64 Disk Box.app
APPS = /Applications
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
app: build ## Make the Mac app, in target
	rm -rf "$(APP)"
	mkdir -p "$(APP)/Contents/MacOS" "$(APP)/Contents/Resources"
	cp target/release/c64-disk-box "$(APP)/Contents/MacOS/"
	cp mac/icon.icns LICENSE "$(APP)/Contents/Resources/"
	sed "s/VERSION/$$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)/" mac/Info.plist > "$(APP)/Contents/Info.plist"
	codesign --force --sign - "$(APP)"
install: app ## Put the Mac app in Applications
	@! pgrep -qf "^$(APPS)/C64 Disk Box.app/" || { echo "Quit C64 Disk Box first."; exit 1; }
	rm -rf "$(APPS)/C64 Disk Box.app"
	cp -R "$(APP)" "$(APPS)/"
