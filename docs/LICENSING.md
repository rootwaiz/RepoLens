# RepoLens Licensing Policy & Migration Notes

RepoLens is **Source-Available** software. Its source code is publicly accessible for inspection and noncommercial use under the PolyForm Noncommercial License 1.0.0; commercial-purpose use requires separate authorization.

---

## 1. Current License

- **License:** PolyForm Noncommercial License 1.0.0
- **SPDX Identifier:** `PolyForm-Noncommercial-1.0.0`
- **License Text:** [LICENSE](../LICENSE)
- **Official License URL:** [https://polyformproject.org/licenses/noncommercial/1.0.0](https://polyformproject.org/licenses/noncommercial/1.0.0)
- **Copyright Holder:** **Waiz** ([https://github.com/rootwaiz](https://github.com/rootwaiz))
- **Required Notice:** `Required Notice: Copyright (c) 2026 Waiz`
- **Effective Date:** **December 31, 2026**

Under the [PolyForm Noncommercial License 1.0.0](../LICENSE):

- **Noncommercial use is permitted:** Any noncommercial purpose—including personal study, research, experimentation, hobby projects, and qualifying noncommercial organizations as defined in the license—is permitted.
- **Commercial-purpose use is not included:** Any use for a commercial purpose is outside the noncommercial grant and requires separate authorization.
- **Modifications and redistribution:** Changes, new works, and redistribution are permitted for noncommercial purposes subject to the license conditions, including preserving `Required Notice: Copyright (c) 2026 Waiz` and providing a copy of the license terms or its URL (`https://polyformproject.org/licenses/noncommercial/1.0.0`).

Refer to [LICENSE](../LICENSE) for the complete, authoritative license terms.

---

## 2. Commercial Licensing

Commercial-purpose use of RepoLens requires a separately negotiated commercial license or written authorization.

- The copyright holder (**Waiz**) can grant separate licenses only to rights that they own or are authorized to license.
- Commercial licensing inquiries can be directed to **Waiz** via [https://github.com/rootwaiz](https://github.com/rootwaiz).

---

## 3. License Migration History (Prior MIT Licensing)

Prior to **December 31, 2026**, historical revisions of RepoLens were distributed under the **MIT License**:

- **Historical MIT commit range:** Commits `71832d7` through `4a9ba35`.
- **Historical MIT copies:** Copies obtained from those historical revisions (`71832d7` through `4a9ba35`) retain their original MIT License permissions for those exact revisions.
- **Distributions on or after December 31, 2026:** All new distributions, releases, and subsequent changes on or after **December 31, 2026** are governed by the **PolyForm Noncommercial License 1.0.0** (`PolyForm-Noncommercial-1.0.0`).

---

## 4. Third-Party Dependencies

RepoLens incorporates third-party Rust and JavaScript/TypeScript packages. All third-party dependencies retain their own respective licenses; the PolyForm Noncommercial License 1.0.0 applies to RepoLens itself and does not alter the license terms of upstream dependencies.

See the dependency manifests and lockfiles for exact package versions and dependency trees:

- Rust workspace dependencies: [Cargo.toml](../Cargo.toml), [crates/repolens-core/Cargo.toml](../crates/repolens-core/Cargo.toml), [src-tauri/Cargo.toml](../src-tauri/Cargo.toml), and [Cargo.lock](../Cargo.lock)
- Frontend dependencies: [package.json](../package.json) and [pnpm-lock.yaml](../pnpm-lock.yaml)

---

## 5. Future Contributor Policy

RepoLens does **not** currently include or require a Contributor License Agreement (CLA), and the copyright holder does not claim exclusive commercial relicensing rights over future external contributions.

**Future governance requirement:** If RepoLens accepts external contributions and seeks to include or relicense those contributions under separate commercial licenses in the future, an appropriate contributor agreement or explicit permission from the respective contributors would be required.
