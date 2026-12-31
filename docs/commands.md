# Supported commands

| Command        | Signature                                      | Supported options                                              |
|----------------|------------------------------------------------|----------------------------------------------------------------|
| `PING`         | `PING [message]`                               | —                                                              |
| `GET`          | `GET key`                                      | —                                                              |
| `SET`          | `SET key value [condition] [GET] [expiry]`     | `NX`, `XX`, `IFEQ`, `IFNE`, `IFDEQ`, `IFDNE`, `GET`, `EX`, `PX`, `EXAT`, `PXAT`, `KEEPTTL` |
| `DEL`          | `DEL key [key …]`                              | —                                                              |
| `GETDEL`       | `GETDEL key`                                   | —                                                              |
| `DIGEST`       | `DIGEST key`                                   | —                                                              |
| `EXISTS`       | `EXISTS key [key …]`                           | —                                                              |
| `MGET`         | `MGET key [key …]`                             | —                                                              |
| `MSET`         | `MSET key value [key value …]`                 | —                                                              |
| `STRLEN`       | `STRLEN key`                                   | —                                                              |
| `INCR`         | `INCR key`                                     | —                                                              |
| `DECR`         | `DECR key`                                     | —                                                              |
| `INCRBY`       | `INCRBY key increment`                         | —                                                              |
| `DECRBY`       | `DECRBY key decrement`                         | —                                                              |
| `LPUSH`        | `LPUSH key element [element …]`                | —                                                              |
| `RPUSH`        | `RPUSH key element [element …]`                | —                                                              |
| `LPUSHX`       | `LPUSHX key element [element …]`               | —                                                              |
| `RPUSHX`       | `RPUSHX key element [element …]`               | —                                                              |
| `LPOP`         | `LPOP key [count]`                             | —                                                              |
| `RPOP`         | `RPOP key [count]`                             | —                                                              |
| `LLEN`         | `LLEN key`                                     | —                                                              |
| `LINDEX`       | `LINDEX key index`                             | —                                                              |
| `LSET`         | `LSET key index element`                       | —                                                              |
| `LRANGE`       | `LRANGE key start stop`                        | —                                                              |
| `SADD`         | `SADD key member [member …]`                   | —                                                              |
| `SMEMBERS`     | `SMEMBERS key`                                 | —                                                              |
| `SISMEMBER`    | `SISMEMBER key member`                         | —                                                              |
| `SMISMEMBER`   | `SMISMEMBER key member [member …]`             | —                                                              |
| `SRANDMEMBER`  | `SRANDMEMBER key [count]`                      | —                                                              |
| `SCARD`        | `SCARD key`                                    | —                                                              |
| `SMOVE`        | `SMOVE source destination member`              | —                                                              |
| `SPOP`         | `SPOP key [count]`                             | —                                                              |
| `SREM`         | `SREM key member [member …]`                   | —                                                              |
| `EXPIRE`       | `EXPIRE key seconds`                           |                                                                |
| `PEXPIRE`      | `PEXPIRE key milliseconds`                     |                                                                |
| `EXPIREAT`     | `EXPIREAT key unix-secs`                       |                                                                |
| `PEXPIREAT`    | `PEXPIREAT key unix-ms`                        |                                                                |
| `TTL`          | `TTL key`                                      | —                                                              |
| `PTTL`         | `PTTL key`                                     | —                                                              |
| `EXPIRETIME`   | `EXPIRETIME key`                               | —                                                              |
| `PEXPIRETIME`  | `PEXPIRETIME key`                              | —                                                              |
| `PERSIST`      | `PERSIST key`                                  | —                                                              |
| `KEYS`         | `KEYS pattern`                                 | —                                                              |
| `DBSIZE`       | `DBSIZE`                                       | —                                                              |
| `SELECT`       | `SELECT index`                                 | —                                                              |
| `FLUSHDB`      | `FLUSHDB [ASYNC\|SYNC]`                        | `ASYNC`, `SYNC`                                                |

`—` indicates Redis has no options for this command. Empty cells indicate Redis has options that are not yet supported.

### SET option groups

`condition` and `expiry` are mutually exclusive within each group. At most one from each group may be specified.

**Condition** (write only if condition holds):

| Option      | Description                                                        |
|-------------|--------------------------------------------------------------------|
| `NX`        | Set if the key does **not** exist                                  |
| `XX`        | Set if the key **already** exists                                  |
| `IFEQ val`  | Set if the current value **equals** `val`                          |
| `IFNE val`  | Set if the current value **does not equal** `val`                  |
| `IFDEQ hash`| Set if the XXH3 digest of the current value **equals** `hash`      |
| `IFDNE hash`| Set if the XXH3 digest of the current value **does not equal** `hash` |

**Expiry:**

| Option           | Description                                        |
|------------------|----------------------------------------------------|
| `EX seconds`     | Expire after `seconds` seconds                     |
| `PX milliseconds`| Expire after `milliseconds` milliseconds           |
| `EXAT unix-secs` | Expire at the given Unix timestamp (seconds)       |
| `PXAT unix-ms`   | Expire at the given Unix timestamp (milliseconds)  |
| `KEEPTTL`        | Retain the existing TTL (no TTL if none was set)   |

**Return value:**

| Flag  | Description                                                     |
|-------|-----------------------------------------------------------------|
| `GET` | Return the previous value before the write (or `nil` if absent) |

### KEYS patterns

`KEYS` matches key names against a glob-style pattern:

| Pattern   | Description                                          |
|-----------|------------------------------------------------------|
| `*`       | Matches any sequence of characters, including none   |
| `?`       | Matches exactly one character                        |
| `[abc]`   | Matches one character from the set                   |
| `[a-z]`   | Matches one character from the range                 |
| `[^abc]`  | Matches one character **not** in the set             |
| `\*`      | Matches a literal `*` (same for other metacharacters)|

No pattern is rejected as malformed — an odd one simply matches few keys or none, and `KEYS` returns an empty array. An unterminated character class ends where the pattern does, so `[foo` is the class `{f, o}` over a single character.

Matching is byte-oriented and case-sensitive: `?` matches one *byte*, so a multi-byte UTF-8 character takes as many `?` as it has bytes.
