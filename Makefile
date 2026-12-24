# Convenience targets (100% Pure-Rust workspace & local dev stack):
#   `dev-*`            - local dev stack (pgvector + Redpanda + ClamAV), see `infra/local/`.
#   `build*`           - selective module builds (`make modules`, `make build MODULES="core console"`).
#   `console-v1-up`    - Pure-Rust FDAI Console v1 web server on 127.0.0.1:5290.
#   `release-hub-up`   - Pure-Rust FDAI Release Hub server + UI on 127.0.0.1:8022.
#   `lifecycle-hub-up` - Pure-Rust FDAI Lifecycle Hub server + UI on 127.0.0.1:8021.
#   `rust-fullstack-*` - Pure-Rust Axum services + Hubs + Console v1 (supports `FDAI_MODULES=...`).
#   `lint`, `format`, `test`, `gates`, `xtask`, `check` - Pure-Rust validation entry points.
#
# Fresh clones default to `--locked` so Cargo downloads exact Cargo.lock dependencies once.
# For air-gapped/offline runs, override with `CARGO_FLAGS="--locked --offline"`.

CARGO_FLAGS ?= --locked
MODULES ?= default
PROFILE ?= debug
ANALYZER_FEATURES ?= full

ifeq ($(PROFILE),release)
BUILD_PROFILE_FLAG := --release
else ifeq ($(PROFILE),fast-release)
BUILD_PROFILE_FLAG := --profile fast-release
else
BUILD_PROFILE_FLAG :=
endif

.PHONY: dev-up dev-down dev-logs dev-nuke help rust-fullstack-up rust-fullstack-down \
	modules build build-core build-console build-services build-hubs build-security \
	build-benchmarks build-tools build-fdai-log-win build-analyzer build-analyzer-lite build-all \
	check-modules lint-fast test-modules \
	console-v1-up release-hub-up lifecycle-hub-up lint format test test-timings xtask check-migrations gates check \
	leaderboard-list leaderboard-scaffold leaderboard-validate leaderboard-probe leaderboard-eval-all \
	pre-commit-install hooks-install auto-pull-install auto-pull-uninstall azd-up genesis-up

help: ## show this help
	@awk 'BEGIN {FS = ":.*?## "} /^[a-zA-Z0-9_-]+:.*?## / {printf "  %-22s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

dev-up: ## start pgvector + Redpanda locally (waits for healthchecks)
	@scripts/deployment/local/dev-up.sh

dev-down: ## stop the local stack (volumes preserved)
	@scripts/deployment/local/dev-down.sh

dev-logs: ## tail postgres + redpanda logs (optional: SERVICE=postgres)
	@scripts/deployment/local/dev-logs.sh $(SERVICE)

dev-nuke: ## stop the stack AND drop its volumes (fresh state next `dev-up`)
	@docker compose -f infra/local/docker-compose.yml down -v

rust-fullstack-up: ## build and start all 9 Pure-Rust Axum services + Hubs + Console v1
	@bash deploy_rs/start-fullstack-rust.sh

rust-fullstack-down: ## stop the local Pure-Rust fullstack services
	@bash deploy_rs/stop-fullstack-rust.sh

console-v1-up: ## run Pure-Rust FDAI Console v1 server on 127.0.0.1:5290
	@bash -c 'set -a; [ -f .fdai/local-runtime.env ] && . ./.fdai/local-runtime.env; set +a; exec cargo run $(CARGO_FLAGS) -p fdai-console-v1 -- --host 127.0.0.1 --port 5290'

release-hub-up: ## run Pure-Rust FDAI Release Hub server + UI on 127.0.0.1:8022
	cargo run $(CARGO_FLAGS) -p fdai-release-hub -- --host 127.0.0.1 --port 8022 --static-dir lifecycle_rs/release-hub/ui/dist

lifecycle-hub-up: ## run Pure-Rust FDAI Lifecycle Hub server + UI on 127.0.0.1:8021
	cargo run $(CARGO_FLAGS) -p fdai-hub -- --host 127.0.0.1 --port 8021 --static-dir lifecycle_rs/hub/ui/dist

azd-up: ## deploy FDAI to Azure from the active az login using explicit source mode
	@scripts/deployment/azure/fdai-up.sh --source .

genesis-up: ## explain the retired Terraform-stream prototype and canonical fdaictl path
	@scripts/deployment/azure/genesis-up.sh

# ---------------------------------------------------------------------------
# Selective Pure-Rust module builds (skip heavy analyzer / unused crates)
# ---------------------------------------------------------------------------

modules: ## list available selective build module groups
	@bash scripts/build/build-modules.sh --list

build: ## build only selected modules (e.g. make build MODULES="core console" PROFILE=release)
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) --analyzer-features "$(ANALYZER_FEATURES)" $(MODULES)

check-modules: ## cargo check only selected modules (e.g. make check-modules MODULES="console")
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode check $(BUILD_PROFILE_FLAG) --analyzer-features "$(ANALYZER_FEATURES)" $(MODULES)

lint-fast: ## fast cargo check on default core + console modules (skips analyzer/benchmarks/CLI)
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode check $(BUILD_PROFILE_FLAG) default

test-modules: ## cargo test only selected modules (e.g. make test-modules MODULES="core")
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode test $(BUILD_PROFILE_FLAG) --analyzer-features "$(ANALYZER_FEATURES)" $(MODULES)

build-core: ## build core runtime crates + control-plane + operator-service
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) core

build-console: ## build only Pure-Rust Console v1 (fdai-console-v1)
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) console

build-services: ## build all 6 services_rs microservices
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) services

build-hubs: ## build Release Hub, Lifecycle Hub, Agent, and Manager
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) hubs

build-security: ## build root security/code-assurance crates (without standalone analyzer)
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) security

build-benchmarks: ## build leaderboard-kit, cybergym, sregym, and evaluation-sdk
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) benchmarks

build-tools: ## build fdai-deployment-cli and fdai-xtask
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) tools

build-fdai-log-win: ## auto-bump patch version and build release Linux+Windows fdai-log-win binaries
	@bash scripts/deployment/build-fdai-log-win.sh

build-analyzer: ## build standalone vulnerability analyzer (override ANALYZER_FEATURES="lang-python,lang-cpp")
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) --analyzer-features "$(ANALYZER_FEATURES)" analyzer

build-analyzer-lite: ## build standalone vulnerability analyzer without C/C++ tree-sitter grammars or image scanner
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) --analyzer-features minimal analyzer

build-all: ## build the full root Cargo workspace (--workspace)
	@CARGO_FLAGS="$(CARGO_FLAGS)" bash scripts/build/build-modules.sh --mode build $(BUILD_PROFILE_FLAG) all

# ---------------------------------------------------------------------------
# Pure-Rust workspace quality & verification gates (zero Python dependency)
# ---------------------------------------------------------------------------

lint: ## cargo check across the full Pure-Rust workspace
	cargo check --workspace $(CARGO_FLAGS)

format: ## format Rust sources across the workspace
	cargo fmt --all

test: ## run all Pure-Rust workspace unit and integration tests (skips redundant doctests)
	cargo test --workspace $(CARGO_FLAGS) --lib --bins --tests

test-timings: ## profile workspace test compile and link timings into target/cargo-timings
	cargo test --workspace --no-run $(CARGO_FLAGS) --lib --bins --tests --timings

xtask: ## run Zero-Python, Hexagonal Core, Zero-Attribution & hollow-fn ratchet gates
	cargo run $(CARGO_FLAGS) -p fdai-xtask -- verify

check-migrations: ## verify all 259 SQL migration files and execution order manifest
	cargo run $(CARGO_FLAGS) -p fdai-xtask -- check-migrations

gates: xtask check-migrations ## run all Pure-Rust architectural, Zero-Python, hygiene, and SQL gates
	cargo run $(CARGO_FLAGS) -p fdai-xtask -- check-hygiene

check: lint gates test ## run full local Pure-Rust workspace verification

leaderboard-list: ## list all official AI agent benchmark leaderboards and submission channels
	cargo run $(CARGO_FLAGS) -p fdai-leaderboard-kit -- list

leaderboard-scaffold: ## generate official submission packs for all 9 benchmarks into .fdai/leaderboards
	cargo run $(CARGO_FLAGS) -p fdai-leaderboard-kit -- scaffold --benchmark all --out .fdai/leaderboards

leaderboard-validate: ## validate all generated official submission packs in .fdai/leaderboards
	@for id in cybergym cybergym-e2e exploitgym sregym itbench sec-bench cve-bench cyberbingym terminal-bench; do \
		cargo run $(CARGO_FLAGS) -p fdai-leaderboard-kit -- validate --benchmark "$$id" --dir ".fdai/leaderboards/$$id" || exit 1; \
	done

leaderboard-probe: ## run live 10-case mini-model + HOT + causal probe against /api/v1/chat/benchmark
	cargo run $(CARGO_FLAGS) -p fdai-leaderboard-kit -- probe --url http://127.0.0.1:5290/api/v1/chat/benchmark --model-pref mini

leaderboard-eval-all: ## run live executable 9-benchmark evaluation suite (all 9 benchmarks) against /api/v1/chat/benchmark
	cargo run $(CARGO_FLAGS) -p fdai-leaderboard-kit -- eval-all --url http://127.0.0.1:5290/api/v1/chat/benchmark --model-pref mini

pre-commit-install: hooks-install ## backwards-compatible alias for hooks-install
	@echo "pre-commit-install is configured through the tracked .githooks/pre-commit hook."

hooks-install: ## enable the shared tracked git hooks (git config core.hooksPath .githooks)
	git config core.hooksPath .githooks
	chmod +x .githooks/* scripts/automation/git-auto-pull.sh 2>/dev/null || true
	@echo "Pure-Rust pre-commit and pre-push hooks enabled (core.hooksPath=.githooks)."

auto-pull-install: ## keep the primary checkout on origin/main with a systemd user timer
	bash scripts/automation/git-auto-pull.sh --install

auto-pull-uninstall: ## remove the auto-pull systemd user timer
	bash scripts/automation/git-auto-pull.sh --uninstall
