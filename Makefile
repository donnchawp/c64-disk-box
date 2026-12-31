.PHONY: help run test build check app zip install
APP = target/C64 Disk Box.app
APPS = /Applications
OUT = target/zip/C64 Disk Box
ZIP = target/C64-Disk-Box-Mac.zip
help: ## Show this list
	@grep -E '^[a-z]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/'
run: ## Start the app, built quickly rather than small
	cargo run --profile quick
test: ## Run the tests
	cargo test --lib
build: ## Build the small release version
	cargo build --release
check: ## Look for likely mistakes
	cargo clippy --all-targets -- -D warnings
# Puts the program $(1) in the app $(2).
define bundle
	rm -rf "$(2)"
	mkdir -p "$(2)/Contents/MacOS" "$(2)/Contents/Resources"
	cp "$(1)" "$(2)/Contents/MacOS/c64-disk-box"
	cp mac/icon.icns LICENSE "$(2)/Contents/Resources/"
	sed "s/VERSION/$$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)/" mac/Info.plist > "$(2)/Contents/Info.plist"
	codesign --force --sign - "$(2)"
endef
app: build ## Make the Mac app, in target
	$(call bundle,target/release/c64-disk-box,$(APP))
# The zip has the source of the last commit in it, so the app has to be built from that too.
# The remapping keeps the names of your own folders out of the program.
zip: ## Make the Mac download for Apple silicon and Intel, in target
	@test -z "$$(git status --porcelain --untracked-files=no)" || { echo "Commit your changes first."; exit 1; }
	rustup target add aarch64-apple-darwin x86_64-apple-darwin
	MACOSX_DEPLOYMENT_TARGET=11.0 RUSTFLAGS="--remap-path-prefix=$$HOME=/home --remap-path-prefix=$(CURDIR)=/src" \
		cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin
	rm -rf target/zip "$(ZIP)"
	mkdir -p "$(OUT)"
	lipo -create -output target/zip/c64-disk-box target/aarch64-apple-darwin/release/c64-disk-box target/x86_64-apple-darwin/release/c64-disk-box
	@! strings -a -arch all target/zip/c64-disk-box | grep -F "$$HOME" || { echo "Your home folder is named in the program."; exit 1; }
	$(call bundle,target/zip/c64-disk-box,$(OUT)/C64 Disk Box.app)
	cp LICENSE "mac/Read me first.txt" "$(OUT)/"
	git archive --format=tar.gz -o "$(OUT)/source.tar.gz" HEAD . ':!docs'
	ditto -c -k --norsrc --keepParent "$(OUT)" "$(ZIP)"
	@echo "Made $(ZIP)"
install: app ## Put the Mac app in Applications
	@! pgrep -qf "^$(APPS)/C64 Disk Box.app/" || { echo "Quit C64 Disk Box first."; exit 1; }
	rm -rf "$(APPS)/C64 Disk Box.app"
	cp -R "$(APP)" "$(APPS)/"
