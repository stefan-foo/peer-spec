# E2E-001 Design

## Flow

```mermaid
flowchart LR
    Harness -->|DevTools protocol| Window[Main window]
    Window --> Reader
    Reader --> Screenshot
```

## Code

```rust
/// Opens the fixture document and returns its title.
fn open(document: &str) -> Result<String, std::io::Error> {
    let source = std::fs::read_to_string(document)?;
    Ok(source.lines().next().unwrap_or_default().to_owned())
}
```
