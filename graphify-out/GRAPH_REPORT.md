# Graph Report - .  (2026-07-05)

## Corpus Check
- Corpus is ~2,678 words - fits in a single context window. You may not need a graph.

## Summary
- 106 nodes · 178 edges · 13 communities (10 shown, 3 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 6 edges (avg confidence: 0.61)
- Token cost: 0 input · 0 output

## Community Hubs (Navigation)
- [[_COMMUNITY_GIF Grid UI Components|GIF Grid UI Components]]
- [[_COMMUNITY_Main Application Controller|Main Application Controller]]
- [[_COMMUNITY_Local Cache Management|Local Cache Management]]
- [[_COMMUNITY_API UI Integration Bridge|API UI Integration Bridge]]
- [[_COMMUNITY_User Documentation Concepts|User Documentation Concepts]]
- [[_COMMUNITY_Configuration and Entry Point|Configuration and Entry Point]]
- [[_COMMUNITY_Clipboard Utilities|Clipboard Utilities]]
- [[_COMMUNITY_OpenCode Config Schema|OpenCode Config Schema]]
- [[_COMMUNITY_OpenCode Plugin Dependencies|OpenCode Plugin Dependencies]]
- [[_COMMUNITY_Package Metadata|Package Metadata]]

## God Nodes (most connected - your core abstractions)
1. `GifSearchApp` - 25 edges
2. `GifResult` - 17 edges
3. `GifGrid` - 16 edges
4. `GifCell` - 8 edges
5. `save()` - 7 edges
6. `load_config()` - 6 edges
7. `gif-search` - 6 edges
8. `parse_search_response()` - 5 edges
9. `sync_manifest()` - 5 edges
10. `load_cached()` - 5 edges

## Surprising Connections (you probably didn't know these)
- `GifSearchApp` --uses--> `GifResult`  [INFERRED]
  gif_searcher/ui/app.py → gif_searcher/api.py
- `GifSearchApp` --uses--> `GifGrid`  [INFERRED]
  gif_searcher/ui/app.py → gif_searcher/ui/grid.py
- `load_cached()` --references--> `GifResult`  [EXTRACTED]
  gif_searcher/cache.py → gif_searcher/api.py
- `save()` --references--> `GifResult`  [EXTRACTED]
  gif_searcher/cache.py → gif_searcher/api.py
- `GifCell` --uses--> `GifResult`  [INFERRED]
  gif_searcher/ui/grid.py → gif_searcher/api.py

## Import Cycles
- None detected.

## Hyperedges (group relationships)
- **Application Configuration** — readme_config_toml, readme_api_key, readme_per_page, readme_klipy_api_key [EXTRACTED 1.00]
- **User Interface Interactions** — readme_search_window, readme_keyboard_shortcuts, readme_infinite_scroll [EXTRACTED 1.00]

## Communities (13 total, 3 thin omitted)

### Community 0 - "GIF Grid UI Components"
Cohesion: 0.16
Nodes (9): GifResult, GifCell, GifGrid, QWidget, True when any cell in the bottom row is currently on screen., Rebuild the grid. fetch(url, on_data) is the caller's async downloader;, Add more results at the end of the grid without clearing it., QLabel (+1 more)

### Community 1 - "Main Application Controller"
Cohesion: 0.17
Nodes (4): GifSearchApp, Async download for the grid. Serves both Giphy urls and cached file://         u, QNetworkReply, QWidget

### Community 2 - "Local Cache Management"
Cohesion: 0.24
Nodes (13): _compress(), gif_path(), load_cached(), Path, On-disk gif cache. Every copied gif is saved here, and the launch screen shows t, Cached gifs as GifResults, most-recent first. Both urls point at the local     f, Shrink a large gif via ImageMagick. Falls back to the original bytes if     magi, Cache the gif and bump it to the front of the manifest. Compression only     run (+5 more)

### Community 3 - "API UI Integration Bridge"
Cohesion: 0.29
Nodes (7): build_search_url(), _gif_variant(), parse_search_response(), Klipy API — pure functions, no networking. UI layer does the I/O., Return the GIF entry for a given size bucket, or None., Main window: search box on top, gif grid below, hint bar at the bottom., Keyboard-navigable grid of animated gif thumbnails.

### Community 4 - "User Documentation Concepts"
Cohesion: 0.27
Nodes (10): api_key, config.toml, gif command, gif-search, infinite scroll pagination, keyboard shortcuts, Klipy API, KLIPY_API_KEY (+2 more)

### Community 5 - "Configuration and Entry Point"
Cohesion: 0.36
Nodes (6): Config, get_api_key(), load_config(), Load config from KLIPY_API_KEY env var and ~/.config/gif-search/config.toml., Klipy API key from KLIPY_API_KEY env var, or ~/.config/gif-search/config.toml., main()

### Community 6 - "Clipboard Utilities"
Cohesion: 0.38
Nodes (6): copy_file(), have_wl_copy(), Path, Clipboard helpers. Uses wl-copy (daemonizes, so clipboard survives app exit on W, Copy a file *reference* (not its bytes) as text/uri-list. Web apps like     Elem, _wl_copy()

## Knowledge Gaps
- **6 isolated node(s):** `$schema`, `plugin`, `@opencode-ai/plugin`, `gif-search`, `KLIPY_API_KEY` (+1 more)
  These have ≤1 connection - possible missing edges or undocumented components.
- **3 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `GifSearchApp` connect `Main Application Controller` to `GIF Grid UI Components`, `API UI Integration Bridge`, `Configuration and Entry Point`?**
  _High betweenness centrality (0.262) - this node is a cross-community bridge._
- **Why does `GifResult` connect `GIF Grid UI Components` to `Main Application Controller`, `Local Cache Management`, `API UI Integration Bridge`?**
  _High betweenness centrality (0.212) - this node is a cross-community bridge._
- **Why does `GifGrid` connect `GIF Grid UI Components` to `Main Application Controller`, `API UI Integration Bridge`?**
  _High betweenness centrality (0.141) - this node is a cross-community bridge._
- **Are the 2 inferred relationships involving `GifSearchApp` (e.g. with `GifResult` and `GifGrid`) actually correct?**
  _`GifSearchApp` has 2 INFERRED edges - model-reasoned connections that need verification._
- **Are the 3 inferred relationships involving `GifResult` (e.g. with `GifSearchApp` and `GifCell`) actually correct?**
  _`GifResult` has 3 INFERRED edges - model-reasoned connections that need verification._
- **Are the 2 inferred relationships involving `GifGrid` (e.g. with `GifSearchApp` and `GifResult`) actually correct?**
  _`GifGrid` has 2 INFERRED edges - model-reasoned connections that need verification._
- **What connects `$schema`, `plugin`, `@opencode-ai/plugin` to the rest of the system?**
  _23 weakly-connected nodes found - possible documentation gaps or missing edges._