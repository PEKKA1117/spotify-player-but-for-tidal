#!/usr/bin/env bash
# One-off probe for spec 0032 (artist-tracking playlists, issue #125). Paste
# back artist-tracking-probe-output.txt; delete the script once recorded.
#
# Usage: scripts/tidal-artist-tracking-probe.sh [--write] [ARTIST_ID...]
#   ARTIST_ID  artists to probe (the number in tidal.com/browse/artist/<id>);
#              none = your three most recently favorited
#   --q2-only  only Q2 (no Q1, Q3, playlist fields or Q4)
#   --write    also probe the playlist description limit: creates ONE private
#              playlist "tidal-player probe 0032 (delete me)", edits its
#              description a few times and deletes it again (also on Ctrl-C)
#
# Questions (spec 0032 "Facts vs. assumptions"):
#   Q1 Are artists/{id}/albums (plain and EPSANDSINGLES) ordered newest first?
#      Does orderBy=RELEASE_DATE change anything? Is releaseDate always there?
#   Q2 Does Appears on (filter=COMPILATIONS) list the other artists' singles
#      the artist is FEATURED on? Cross-checked against the contributor
#      (credits) list's FEATURED tracks
#   Q3 Do album tracks carry `isrc`, and which date fields do they carry?
#   Q4 (--write) Tidal's description length limit: rejected or truncated,
#      counted in characters or bytes, and do newlines survive?
#
# About 30 GET requests (more with more artists), 1 s apart; with --write
# about 20 writes more. Requires: bash, curl, jq.
#
# Logging in creates a session on your account that the script cannot revoke
# (spec 0002 "Facts"); it expires server-side like any other.

set -euo pipefail

WRITE=0
Q2ONLY=0
ARTISTS=()
for a in "$@"; do
  case $a in
    --write) WRITE=1 ;;
    --q2-only) Q2ONLY=1 ;;
    ''|*[!0-9]*) sed -n "6,11p" "$0" >&2; exit 2 ;;
    *) ARTISTS+=("$a") ;;
  esac
done

CLIENT_ID="fX2JxdmntZWK0ixT"
CLIENT_SECRET="1Nn9AfDAjxrgJFJbKNWLeAyKGVGmINuXPPLHVXAvxAg="
AUTH="https://auth.tidal.com/v1/oauth2"
API="https://api.tidal.com/v1"
SCOPE="r_usr w_usr w_sub"
OUT="artist-tracking-probe-output.txt"
for bin in curl jq; do command -v "$bin" >/dev/null || { echo "missing: $bin" >&2; exit 1; }; done
WORK=$(mktemp -d)
PROBE_UUID=""
cleanup() {
  if [ -n "$PROBE_UUID" ]; then
    local etag
    etag=$(curl -sS -D - -o /dev/null -H "Authorization: Bearer $ACCESS" \
      "$API/playlists/$PROBE_UUID?countryCode=$CC" | tr -d '\r' | sed -n 's/^[Ee][Tt]ag: //p')
    st=$(curl -sS -o /dev/null -w '%{http_code}' -X DELETE -H "Authorization: Bearer $ACCESS" \
      -H "If-None-Match: $etag" "$API/playlists/$PROBE_UUID?countryCode=$CC" || echo curl-error)
    printf '### delete probe playlist\nstatus: %s\n' "$st" | tee -a "$OUT"
    [ "${st:0:1}" = 2 ] || echo "!! delete it by hand: tidal-player probe 0032 (delete me)" >&2
  fi
  rm -rf "$WORK"
}
trap cleanup EXIT
: >"$OUT"
log() { printf '%s\n' "$*" | tee -a "$OUT"; }

# get NAME PATH [QUERY...] → $WORK/b holds the body, STATUS the code
get() {
  local name=$1 path=$2; shift 2
  local q="countryCode=$CC" kv
  for kv in "$@"; do q+="&$kv"; done
  local sep='?'; [[ $path == *\?* ]] && sep='&'
  sleep 1
  STATUS=$(curl -sS -o "$WORK/b" -w '%{http_code}' -H "Authorization: Bearer $ACCESS" \
    "$API/$path$sep$q" || echo curl-error)
  log "### $name"
  log "GET /$(sed -E 's#users/[0-9]+#users/<me>#; s#[0-9a-f-]{36}#<uuid>#' <<<"$path")$sep$(sed 's/countryCode=[A-Z]*/countryCode=<cc>/' <<<"$q")"
  log "status: $STATUS"
  [ "$STATUS" = 429 ] && { log "stopped: rate limited"; exit 1; }
  return 0
}
show() { jq -c "$1" "$WORK/b" 2>/dev/null | tee -a "$OUT" || log "(not JSON: $(head -c 200 "$WORK/b"))"; log ""; }

# An album row: what Q1/Q2 look at
ALBUM='{id, type, releaseDate, streamStartDate, title, main: ([.artists[]? | select(.type=="MAIN") | .name] | join(", ")), artists: [.artists[]? | "\(.name)/\(.type)"]}'

log "# tidal-artist-tracking-probe $(date -u +%FT%TZ)"
log ""

# --- Device-flow login (as the other probes; nothing about it is logged) ---
curl -sS -X POST "$AUTH/device_authorization" \
  --data-urlencode "client_id=$CLIENT_ID" --data-urlencode "scope=$SCOPE" >"$WORK/dev.json"
DEVICE_CODE=$(jq -r .deviceCode "$WORK/dev.json")
USER_CODE=$(jq -r .userCode "$WORK/dev.json")
VERIFY=$(jq -r .verificationUri "$WORK/dev.json")
INTERVAL=$(jq -r '.interval // 5' "$WORK/dev.json")
EXPIRES=$(jq -r '.expiresIn // 300' "$WORK/dev.json")
COMPLETE=$(jq -r '.verificationUriComplete // empty' "$WORK/dev.json")
LINK=${COMPLETE:-$VERIFY}
[[ $LINK == http* ]] || LINK="https://$LINK"
echo
echo "Open $LINK and enter the code $USER_CODE (not written to $OUT)."
# Open it in the browser when there is one (the code is filled in when Tidal
# gave the complete link); the line above stays for a headless run.
if command -v xdg-open >/dev/null && [ -n "${WAYLAND_DISPLAY:-}${DISPLAY:-}" ]; then
  xdg-open "$LINK" >/dev/null 2>&1 &
  echo "(opened in your browser)"
fi
echo "Waiting for approval (expires in ${EXPIRES}s)..."
deadline=$(( $(date +%s) + EXPIRES ))
while :; do
  sleep "$INTERVAL"
  st=$(curl -sS -o "$WORK/tok.json" -w '%{http_code}' -X POST "$AUTH/token" -u "$CLIENT_ID:$CLIENT_SECRET" \
    --data-urlencode "client_id=$CLIENT_ID" --data-urlencode "device_code=$DEVICE_CODE" \
    --data-urlencode "grant_type=urn:ietf:params:oauth:grant-type:device_code" \
    --data-urlencode "scope=$SCOPE" || echo curl-error)
  [ "$st" = 200 ] && break
  [ "$(jq -r '.error // empty' "$WORK/tok.json" 2>/dev/null || true)" = slow_down ] && INTERVAL=$((INTERVAL + 5))
  [ "$(date +%s)" -ge "$deadline" ] && { log "gave up: code expired"; exit 1; }
done
ACCESS=$(jq -r .access_token "$WORK/tok.json")
CC=$(jq -r .user.countryCode "$WORK/tok.json")
ME=$(jq -r .user_id "$WORK/tok.json")
rm -f "$WORK/tok.json" "$WORK/dev.json"
log "### logged in"
log ""

if [ ${#ARTISTS[@]} -eq 0 ]; then
  get "favorite artists (newest 3)" "users/$ME/favorites/artists" limit=3 order=DATE orderDirection=DESC
  show '[.items[] | {id: .item.id, name: .item.name}]'
  mapfile -t ARTISTS < <(jq -r '.items[]?.item.id' "$WORK/b" 2>/dev/null || true)
fi

for A in "${ARTISTS[@]}"; do
  get "artist $A" "artists/$A"
  show '{id, name}'
  [ "$STATUS" = 200 ] || { log "artist $A not found: skipped"; log ""; continue; }

  if [ "$Q2ONLY" = 0 ]; then
  # Q1: order and dates
  get "Q1 $A EPSANDSINGLES" "artists/$A/albums" filter=EPSANDSINGLES limit=10
  show "{total: .totalNumberOfItems, items: [.items[] | $ALBUM | {id, type, releaseDate, streamStartDate, title}]}"
  cp "$WORK/b" "$WORK/eps.json"
  get "Q1 $A EPSANDSINGLES orderBy=RELEASE_DATE DESC" "artists/$A/albums" filter=EPSANDSINGLES limit=10 orderBy=RELEASE_DATE orderDirection=DESC
  show "[.items[] | {id, releaseDate}]"
  get "Q1 $A albums (plain)" "artists/$A/albums" limit=10
  show "{total: .totalNumberOfItems, items: [.items[] | {id, type, releaseDate, title}]}"
  get "Q1 $A albums (plain) orderBy=RELEASE_DATE DESC" "artists/$A/albums" limit=10 orderBy=RELEASE_DATE orderDirection=DESC
  show "[.items[] | {id, releaseDate}]"
  fi

  # Q2: Appears on vs. the credits' FEATURED tracks
  get "Q2 $A COMPILATIONS" "artists/$A/albums" filter=COMPILATIONS limit=50
  show "{total: .totalNumberOfItems, items: [.items[] | $ALBUM]}"
  cp "$WORK/b" "$WORK/comp.json"
  get "Q2 $A contributor page" "pages/contributor" "artistId=$A" deviceType=BROWSER locale=en_US
  path=$(jq -r '[.rows[]?.modules[]? | select(.type=="ITEM_LIST_WITH_ROLES") | .pagedList.dataApiPath][0] // empty' "$WORK/b" 2>/dev/null || true)
  log "dataApiPath present: $([ -n "$path" ] && echo yes || echo no)"; log ""
  if [ -n "$path" ]; then
    # The whole credits list (most popular first), up to 400 entries
    echo '[]' >"$WORK/cred_all.json"
    off=0; total=1
    while [ "$off" -lt "$total" ] && [ "$off" -lt 400 ]; do
      get "Q2 $A credits offset $off" "$path" deviceType=BROWSER locale=en_US limit=50 "offset=$off"
      [ "$STATUS" = 200 ] || break
      total=$(jq -r '.totalNumberOfItems // 0' "$WORK/b")
      log "total $total, got $(jq '.items | length' "$WORK/b")"; log ""
      jq -s '.[0] + .[1].items' "$WORK/cred_all.json" "$WORK/b" >"$WORK/t" && mv "$WORK/t" "$WORK/cred_all.json"
      off=$((off + 50))
    done
    log "### Q2 $A credits vs. Appears on ($(jq length "$WORK/cred_all.json") credit entries)"
    jq --argjson a "$A" --slurpfile comp "$WORK/comp.json" '
      ($comp[0].items) as $C | ($C | map(.id)) as $cids
      | map(.item as $t | {t: $t, roles: ([.roles[]?.category] | unique),
          me: ([$t.artists[]? | select(.id == $a) | .type][0] // "absent")}) as $E
      | ($E | map(select(.me == "FEATURED"))) as $F
      | ($F | map(.t.album.id) | unique) as $falbums
      | {myTypeOnTrack: ($E | group_by(.me) | map({(.[0].me): length}) | add),
         rolesWhenAbsent: ($E | map(select(.me == "absent") | .roles[]) | group_by(.) | map({(.[0]): length}) | add),
         featuredTracks: ($F | length), featuredAlbums: ($falbums | length),
         featuredAlbumsInAppearsOn: ($falbums | map(select(. as $x | $cids | index($x))) | length),
         featuredNotInAppearsOn: [$F[] | select(.t.album.id as $x | $cids | index($x) | not)
           | {album: .t.album.title, date: .t.album.releaseDate, track: .t.title,
              artists: [.t.artists[]? | "\(.name)/\(.type)"]}][:20],
         appearsOnNotInCredits: [$C[] | select(.id as $x | $falbums | index($x) | not)
           | {title, releaseDate, main: ([.artists[]? | select(.type=="MAIN") | .name] | join(", ")),
              meOnAlbum: ([.artists[]? | select(.id == $a) | .type][0] // "absent"),
              inCreditsAtAll: (.id as $x | [$E[] | select(.t.album.id == $x)] | length > 0)}],
         featuredNewest: ([$F[] | {date: .t.album.releaseDate, stream: .t.streamStartDate, track: .t.title}]
           | sort_by(.date) | reverse | .[:5])}' "$WORK/cred_all.json" | tee -a "$OUT" || log "(compare failed)"
    log ""
  fi

  [ "$Q2ONLY" = 1 ] && continue
  # Q3: track fields, on the newest EP/single
  newest=$(jq -r '[.items[]? | select(.releaseDate != null)] | sort_by(.releaseDate) | last | .id // empty' "$WORK/eps.json" 2>/dev/null || true)
  if [ -n "$newest" ]; then
    get "Q3 $A album $newest tracks" "albums/$newest/tracks" limit=5
    show '{keys: ((.items[0] // {}) | keys), items: [.items[] | {id, title, isrc, streamStartDate, dateAdded,
           albumReleaseDate: .album.releaseDate, artists: [.artists[]? | "\(.name)/\(.type)"], version}]}'
  fi
done

[ "$Q2ONLY" = 1 ] && exit 0

# Playlist fields the baseline could lean on
get "playlist fields (one of mine)" "users/$ME/playlists" limit=1
show '{keys: ((.items[0] // {}) | keys), sample: (.items[0] | {created, lastUpdated, lastItemAddedAt, descriptionLength: (.description // "" | length)})}'

[ "$WRITE" = 1 ] || { log "(--write not given: Q4 skipped)"; exit 0; }

# --- Q4: description limit on a throwaway private playlist ---
sleep 1
st=$(curl -sS -o "$WORK/b" -w '%{http_code}' -X POST -H "Authorization: Bearer $ACCESS" \
  --data-urlencode "title=tidal-player probe 0032 (delete me)" --data-urlencode "description=probe" \
  "$API/users/$ME/playlists?countryCode=$CC" || echo curl-error)
log "### Q4 create probe playlist"; log "status: $st"; log ""
PROBE_UUID=$(jq -r '.uuid // empty' "$WORK/b")
[ -n "$PROBE_UUID" ] || { log "no uuid, Q4 stopped"; exit 1; }

try_desc() {
  local kind=$1 n=$2 sent
  case $kind in
    ascii) sent=$(jq -rn --argjson n "$n" '"tidal-player: line one\nline two {\"a\":[1,2]} <x> & ü\n" + ("x" * $n) | .[:$n]') ;;
    cjk) sent=$(jq -rn --argjson n "$n" '"tidal-player: line one\nline two {\"a\":[1,2]} <x> & ü\n" + ("字" * $n) | .[:$n]') ;;
  esac
  sleep 1
  local st; st=$(curl -sS -o "$WORK/e" -w '%{http_code}' -X POST -H "Authorization: Bearer $ACCESS" \
    --data-urlencode "description=$sent" "$API/playlists/$PROBE_UUID?countryCode=$CC" || echo curl-error)
  sleep 1
  curl -sS -o "$WORK/g" -H "Authorization: Bearer $ACCESS" "$API/playlists/$PROBE_UUID?countryCode=$CC"
  jq -c --arg sent "$sent" --arg st "$st" --arg kind "$kind" --argjson n "$n" \
    --rawfile err "$WORK/e" '
    (.description // "") as $d
    | {kind: $kind, chars: $n, bytes: ($sent | utf8bytelength), status: $st,
       error: (if ($st | startswith("2")) then null else ($err | .[:200]) end),
       back: ($d | length), same: ($d == $sent), prefix: ($sent | startswith($d)),
       newlines: ($d | [match("\n"; "g")] | length), lastUpdated}' "$WORK/g" | tee -a "$OUT"
}
log "### Q4 description: sent vs. read back"
for n in 255 256 500 501 1000 1001 2000 4000 8000; do try_desc ascii "$n"; done
for n in 300 500 1000 2000; do try_desc cjk "$n"; done
log ""
