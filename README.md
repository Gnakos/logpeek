# logpeek

Reads nginx or Apache access logs and tells you what happened: status codes, the paths
people actually hit, which 404s are worth a redirect, how much of the traffic is bots,
and when the spikes were.

No crates - standard library only. One line at a time, so a 4 GB log costs the same
memory as a 4 KB one.

## Why

`grep | awk | sort | uniq -c | sort -rn` answers one question at a time and the
pipeline has to be rebuilt for the next one. This answers the usual handful at once,
and the filters are flags rather than another pipe stage.

## Install

```
cargo install --path .
```

## Usage

```
logpeek <file>... [options]
```

Several files are read as one dataset. `-` reads stdin, which is how rotated logs get
in:

```
zcat /var/log/nginx/access.log.*.gz | logpeek -
```

| Option | | |
| --- | --- | --- |
| `-n, --limit <n>` | `10` | Rows per table |
| `--status <code>` | | Only this status code |
| `--class <n>` | | Only this class, `4` for all 4xx |
| `--path <prefix>` | | Only paths with this prefix |
| `--grep <text>` | | Only paths containing this |
| `--since <date>` | | From this date, inclusive |
| `--until <date>` | | To this date, inclusive |
| `--bots` | | Only bots and tools |
| `--no-bots` | | Exclude bots and tools |
| `--json` | | Machine-readable output |

## Output

```
logpeek access.log -n 5

Window      2026-06-21 00:00:04  ->  2026-06-21 23:59:51
Requests    48211
Unique IPs  3904
Transferred 6.1 GB
Bot traffic 19043 (39%)
Unparsed    12 lines

Status codes
  2xx     44120  #########################
  3xx      1802  #
  4xx      2201  #
  5xx        88

  200     43980  #########################
  301      1802  #
  404      2114  #
  ...

Missing pages (404)
  /offers/summer-2024/         412  ###
  /wp-content/uploads/old.pdf  288  ##
  ...

By hour
  2026-06-21 09:00    2104  ##################
  2026-06-21 10:00    3310  ############################
```

The 404 table is the one that earns its keep after a site migration: anything with a
real referer and a few hundred hits wants a 301.

## Things worth knowing

- Query strings are stripped when grouping, so `/rooms/` and `/rooms/?page=2` count
  together. The path filters still see the full path.
- "Bot" means the user agent contains one of the usual markers - `bot`, `crawler`,
  `spider`, `curl/`, `python-requests`, `ahrefs`, `semrush`, `gptbot` and a few more.
  It is a heuristic, not a verified reverse-DNS check, so treat it as a rough split.
- Timezone offsets in the log are read but not converted. A server's logs are all in
  one timezone, and shifting them would only make the hourly buckets disagree with
  everything else you look at.
- Lines that are not access log entries at all (nginx error log lines, truncated
  writes) are counted as `Unparsed` and otherwise ignored. With a filter active,
  valid-but-excluded lines are reported separately as `Excluded`, so the two are never
  confused.
- `.gz` files are refused with a message telling you to pipe them in, rather than
  pulling in a decompression crate.
- A closed pipe (`logpeek ... | head`) exits 0 instead of complaining.

## Log format

The combined format, which is the nginx and Apache default:

```
$remote_addr - $remote_user [$time_local] "$request" $status $body_bytes_sent "$http_referer" "$http_user_agent"
```

Custom formats are not supported. If yours adds fields at the end it will still parse,
since everything after the user agent is ignored.

## Tests

```
cargo test
```

38 tests over the parser, the filters, the aggregation and the output - including the
awkward lines: escaped quotes in user agents, `-` for byte counts, and the binary junk
scanners send.

## License

MIT
