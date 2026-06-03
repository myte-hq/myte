run-tui:
    cd engine && cargo run
build-node:
    cd engine/myte_node && npm run build
release-node:
    cd engine/myte_node && npm run build:release
bacon:
    cd engine && bacon
add-to package +crates:
    cd engine && cargo add --package {{package}} {{crates}}
