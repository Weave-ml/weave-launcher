# Third-party components

The launcher's own code is MIT (see `LICENSE`).

| Component | License | Use |
| --- | --- | --- |
| Tauri, tauri-plugin-dialog, tauri-plugin-opener | MIT / Apache-2.0 | Desktop shell, dialogs, opening links |
| React, React DOM | MIT | UI |
| Vite | MIT | UI build and dev server |
| Tailwind CSS | MIT | Styling |
| TypeScript | Apache-2.0 | Language/tooling |
| lucide-react | ISC | Icons |
| zustand | MIT | UI state |
| clsx | MIT | Class name composition |
| Rust crates (`reqwest`, `tokio`, `serde`, `zip`, `cafebabe`, `semver`, `toml`, `sha1`, `sha2`, `md-5`, `flate2`, `tar`, `base64`, `uuid`, `dirs`, `tiny_http`, `futures-util`) | MIT / Apache-2.0 | Networking, parsing, archives, hashing |

## Not bundled

| Component | License | Notes |
| --- | --- | --- |
| Minecraft client, assets | Proprietary (Mojang EULA) | Downloaded from Mojang's CDN at install time. Never redistributed. |
| NeoForge / FML / ModLauncher | LGPL-2.1 | Downloaded by the official installer as separate jars. |
| Fabric Loader / Fabric API | Apache-2.0 | Downloaded from Fabric's meta service when a Fabric profile is installed. |
| Temurin JDK | GPL-2.0 with Classpath Exception | Downloaded from Adoptium only when the required Java runtime is missing. |
| Mods | Their own licenses | Downloaded by the user, or from Modrinth/CurseForge at the user's request; never bundled. |

The launcher's own source was ported from the author's earlier private launcher
(same author, no third-party code). No GPL launcher code was forked; the
NoRiskClient launcher (GPL-3.0) was only reviewed for feature ideas.
