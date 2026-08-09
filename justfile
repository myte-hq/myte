# Frontend
run-frontend:
    cd frontend && bun run dev
# Backend
run-backend:
    cd backend && bun run dev
# Engine
gen-types:
    cd engine && cargo test --test export_types
run-tui:
    cd engine && cargo run
build-node:
    cd engine/myte_node && npm run build
release-node:
    cd engine/myte_node && npm run build:release
add-to package +crates:
    cd engine && cargo add --package {{package}} {{crates}}
bacon:
    cd engine && bacon
