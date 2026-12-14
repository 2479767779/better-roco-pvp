# Third-Party Licenses & Data Attributions

Better Roco PVP includes a normalized SQLite game dataset (`data/roco_world.db`) derived in part from open-source community data:

## ColinHong10/NRC_AI

- **Source**: https://github.com/ColinHong10/NRC_AI
- **Used For**: Base 《洛克王国：世界》 pet stats, skill metadata, pet-skill learnset links, evolution chains, ability descriptions, and mark definitions in `data/roco_world.db`.
- **License**: MIT License

```text
MIT License

Copyright (c) 2026 ColinHong

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## roco-claude

- **Source**: https://zyx20180209.github.io/roco-claude/data/raw/pokemon.json
- **Used For**: Base stats, ability descriptions, and additional learnset links synced into `data/roco_world.db` via `scripts/sync_roco_claude.py`.
- **License**: MIT License
