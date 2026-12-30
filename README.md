# RepoLens

### See the history behind your code.

**RepoLens** is an open-source, cross-platform desktop application designed to make Git repository history easier to explore, visualize, and understand.

By transforming commit histories, branches, merges, and repository activity into an interactive visual experience, RepoLens aims to help developers understand not just what changed, but how their codebase evolved over time.

> 🚧 **Status: Early Development**
>
> RepoLens is currently under active development. Features, architecture, and APIs may change as the project evolves.

---

## Overview

Git history contains valuable information about how software evolves. However, understanding complex branching structures, merge relationships, and long commit histories can sometimes be challenging.

RepoLens aims to make that information accessible through an intuitive desktop interface and a dedicated Git analysis engine.

The project is built around three core ideas:

- **Visualize:** Turn Git commit history into an interactive graph.
- **Explore:** Navigate commits, branches, tags, and changes with ease.
- **Understand:** Discover patterns and insights hidden within repository history.

## Planned Features

The following features are part of the initial development roadmap.

- [ ] Local Git repository exploration
- [ ] Interactive commit graph visualization
- [ ] Branch and merge relationship analysis
- [ ] Commit inspection and metadata
- [ ] File-level diff viewer
- [ ] Contributor analytics
- [ ] Repository activity timeline
- [ ] Commit search and filtering
- [ ] Branch comparison
- [ ] Local-first repository analysis

## Technology Stack

RepoLens uses a combination of modern technologies to balance performance, maintainability, and cross-platform compatibility.

| Technology | Purpose |
|---|---|
| Rust | Core engine and Git analysis |
| Tauri 2 | Cross-platform desktop runtime |
| React | User interface |
| TypeScript | Type-safe frontend development |
| Vite | Frontend tooling |
| git2-rs | Git repository access |
| SQLite | Planned local caching |

## Architecture

RepoLens is designed around a modular architecture that separates Git analysis from the desktop application.

```text
RepoLens
│
├── Frontend
│   └── React + TypeScript
│
├── Desktop Runtime
│   └── Tauri 2
│
└── Core Engine
    └── Rust
        ├── Repository Reader
        ├── Commit Analyzer
        ├── Graph Engine
        ├── Reference Explorer
        ├── Diff Analyzer
        └── Analytics Engine
```

The Rust core is intended to remain independent from the Tauri application, allowing its functionality to be reused in other interfaces or tools in the future.

## Design Principles

RepoLens follows a few fundamental principles:

**Local-first**

Repository analysis should happen locally. Your source code and repository history should not need to be uploaded to an external service.

**Read-only by design**

RepoLens is intended to analyze Git repositories without modifying their contents or history.

**Cross-platform**

The application targets Windows, macOS, and Linux.

**Performance-oriented**

Resource-intensive operations belong in the Rust core, while the frontend focuses on visualization and interaction.

**Open source**

The project is developed in the open, with an emphasis on transparency, maintainability, and community contributions.

## Roadmap

| Milestone | Description | Status |
|---|---|---|
| v0.1.0 | Foundation and repository reader | Planned |
| v0.2.0 | Interactive commit graph | Planned |
| v0.3.0 | Commit inspection and diff viewer | Planned |
| v0.4.0 | Analytics and branch comparison | Planned |
| v1.0.0 | Stable cross-platform release | Planned |

The roadmap is subject to change as development progresses.

## Development

RepoLens is being developed with Rust, Tauri, React, and TypeScript.

### Prerequisites

- Rust toolchain
- Node.js
- pnpm
- Tauri development dependencies for your operating system

### Getting Started

Development setup instructions will be published as the initial application scaffold becomes available.

For now, follow the repository's development progress and upcoming documentation.

## Contributing

Contributions, ideas, bug reports, and technical discussions are welcome.

As the project is currently in early development, the architecture and contribution guidelines are still evolving.

Before submitting major changes, consider opening an issue to discuss the proposed implementation.

## License

RepoLens is licensed under the [MIT License](LICENSE).

## Author

**Waiz**

GitHub: [@rootwaiz](https://github.com/rootwaiz)

---

<p align="center">
  <strong>RepoLens</strong>
  <br />
  <em>See the history behind your code.</em>
</p>
