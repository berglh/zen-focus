# Build in Docker, run on the host.
#
# Docker needs sudo on this machine. If you later join the docker group, use: make SUDO= <target>
SUDO ?= sudo
HOST_UID := $(shell id -u)
HOST_GID := $(shell id -g)

COMPOSE = $(SUDO) env HOST_UID=$(HOST_UID) HOST_GID=$(HOST_GID) docker compose
RUN = $(COMPOSE) run --rm dev

.PHONY: image build debug test check fmt shell run run-cli install-dev uninstall-dev clean

APP_ID := com.github.berglh.zen-focus
DEV_SHARE := $(HOME)/.local/share

image:
	$(COMPOSE) build dev

build: image
	$(RUN) cargo build --release --workspace
	$(RUN) glib-compile-schemas data/schemas

debug: image
	$(RUN) cargo build --workspace
	$(RUN) glib-compile-schemas data/schemas

test: image
	$(RUN) cargo test --workspace

check: image
	$(RUN) sh -c "cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings"

fmt: image
	$(RUN) cargo fmt --all

shell: image
	$(RUN) bash

# These run on the host and need libgtk-4-1 and libadwaita-1-0 installed.
# GSETTINGS_SCHEMA_DIR lets a development run find the schema compiled by `make build`.
run:
	GSETTINGS_SCHEMA_DIR=$(CURDIR)/data/schemas ./target/release/zenf-ui

run-cli:
	./target/release/zenf

# Install the desktop file and icons for the current user, so the launcher and Activities
# show the app icon for a development build. Runs on the host, without sudo.
install-dev:
	install -Dm644 data/icons/hicolor/scalable/apps/$(APP_ID).svg $(DEV_SHARE)/icons/hicolor/scalable/apps/$(APP_ID).svg
	install -Dm644 data/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg $(DEV_SHARE)/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg
	install -d $(DEV_SHARE)/applications
	sed 's|@EXEC@|env GSETTINGS_SCHEMA_DIR=$(CURDIR)/data/schemas $(CURDIR)/target/release/zenf-ui|' \
		data/$(APP_ID).desktop.in > $(DEV_SHARE)/applications/$(APP_ID).desktop
	desktop-file-validate $(DEV_SHARE)/applications/$(APP_ID).desktop
	-update-desktop-database $(DEV_SHARE)/applications
	-gtk-update-icon-cache -q -f -t $(DEV_SHARE)/icons/hicolor

uninstall-dev:
	rm -f $(DEV_SHARE)/icons/hicolor/scalable/apps/$(APP_ID).svg
	rm -f $(DEV_SHARE)/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg
	rm -f $(DEV_SHARE)/applications/$(APP_ID).desktop
	-update-desktop-database $(DEV_SHARE)/applications
	-gtk-update-icon-cache -q -f -t $(DEV_SHARE)/icons/hicolor

clean:
	$(RUN) cargo clean
