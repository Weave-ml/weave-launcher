# Third-party components

The launcher's own code is MIT (see `LICENSE`).

| Component | License | Use |
| --- | --- | --- |
| React, React DOM | MIT | UI |
| Vite | MIT | UI build |
| TypeScript | Apache-2.0 | Language/tooling |
| Vitest | MIT | Tests |
| esbuild (via Vite) | MIT | Bundling |
| adm-zip | MIT | Reading mod jars, extracting natives |
| Node.js | MIT | Runtime |

## Not bundled

| Component | License | Notes |
| --- | --- | --- |
| Minecraft client, assets | Proprietary (Mojang EULA) | Downloaded from Mojang's CDN at install time. Never redistributed. |
| NeoForge / FML / ModLauncher | LGPL-2.1 | Downloaded by the official installer as separate jars. |
| Mojang mappings | Mojang license | Not downloaded by this launcher. |
| Mods | Their own licenses | Downloaded by the user or later from Modrinth; never bundled. |

No GPL code is used. The NoRiskClient launcher (GPL-3.0) was not forked; its UX
was only reviewed for feature ideas.
