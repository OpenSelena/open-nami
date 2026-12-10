#!/usr/bin/env sh
set -eu
# Open Nami Installer (Rust binary)
# Usage: curl -fsSL https://raw.githubusercontent.com/OpenSelena/open-nami/main/install.sh | sh
if [ -t 1 ]; then BOLD="$(printf '\\033[1m')"; DIM="$(printf '\\033[2m')"; RESET="$(printf '\\033[0m')"; GREEN="$(printf '\\033[32m')"; RED="$(printf '\\033[31m')"; BRAND="$(printf '\\033[38;5;166m')"; else BOLD=""; DIM=""; RESET=""; GREEN=""; RED=""; BRAND=""; fi
printf "\n"
printf "${BRAND}${BOLD}  █▀█ █▀█ █▀▀ █▀▄█  █▀▄█ █▀█ █▀▄▀█ ▀█▀${RESET}\n"
printf "${BRAND}${BOLD}  █ ▓ █▀▓ █▀▓ █  ▓  █  ▓ █▀█ █ ▓ █  ▓ ${RESET}\n"
printf "${BRAND}${BOLD}  ▀▀▀ ▀   ▀▀▀ ▀  ▀  ▀  ▀ ▀ ▀ ▀   ▀ ▀▀▀${RESET}\n"
printf "  ${DIM}grab any profile. paste. download. done.${RESET}\n\n"
if ! command -v cargo >/dev/null 2>&1; then
  printf "  ${RED}✗${RESET} Rust (cargo) not found\n"
  printf "    Install Rust: ${BOLD}curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh${RESET}\n\n"
  exit 1
fi
printf "  ${GREEN}✓${RESET} cargo found\n"
printf "  ${DIM}• Installing open-nami from GitHub (cargo install)...${RESET}\n"
cargo install --git https://github.com/OpenSelena/open-nami --force
CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"
for alias in nami opennami on; do
  ln -sf open-nami "$CARGO_BIN/$alias" 2>/dev/null || true
done
if command -v open-nami >/dev/null 2>&1; then
  printf "  ${GREEN}✓${RESET} Installed ${DIM}$(open-nami --version 2>/dev/null || echo open-nami)${RESET}\n"
else
  printf "  ${RED}!${RESET} Installed to $CARGO_BIN — add it to PATH:\n    ${BOLD}export PATH=\"$CARGO_BIN:\$PATH\"${RESET}\n"
fi
if command -v gallery-dl >/dev/null 2>&1; then printf "  ${GREEN}✓${RESET} gallery-dl found\n"; else printf "  ${DIM}• gallery-dl/yt-dlp download automatically on first run into ~/.open-nami/bin/${RESET}\n"; fi
if command -v yt-dlp >/dev/null 2>&1; then printf "  ${GREEN}✓${RESET} yt-dlp found\n"; fi
printf "\n  ${BOLD}Ready.${RESET} Run:\n"
printf "    ${BOLD}open-nami${RESET}               ${DIM}# interactive home screen${RESET}\n"
printf "    ${BOLD}open-nami <url-or-user>${RESET} ${DIM}# direct download${RESET}\n\n"