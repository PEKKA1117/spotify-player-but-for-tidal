# Artist-tracking fixtures (spec 0032, AC4)

Written from the shapes recorded by the live probe (spec 0032 "Facts vs.
assumptions", 2026-12-08; its output is in the maintainer's notes, not in the
repository). IDs, titles, names, ISRCs and UUIDs are fakes; keys and value
types are the recorded ones. The test (`../../tracking.rs`) clones each one
and sets the fields a row is about, so a list of 120 releases is 120 copies of
`album_list_item.json`.

- `album_list_item.json`: one entry of `/artists/{id}/albums` (no filter,
  `EPSANDSINGLES` and `COMPILATIONS` share it): `releaseDate` is
  `YYYY-MM-DD`, `streamStartDate` is `YYYY-MM-DDT00:00:00.000+0000`, the
  two often differ
- `album_track.json`: one track of `/albums/{id}/tracks` (bare, no
  `{type, item}` wrapper): it carries `isrc` and `streamStartDate`, and its
  `album` has no `releaseDate`
- `playlist_item.json`: one entry of `/playlists/{uuid}/items`
  (`{type, cut, item}`); `item` carries `isrc`

Error bodies are `../library/error_*.json` and
`../metadata/error_server_500.json`.

**Assumed, not recorded**: that the lists stay in `releaseDate` order past
their first page (spec 0032 A1), so the test serves its long lists sorted.
