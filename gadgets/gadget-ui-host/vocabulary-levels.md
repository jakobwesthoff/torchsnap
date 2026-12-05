# Vocabulary levels

Generated from `vocabulary.json` by the test `the_public_levels_table_matches_the_vocabulary`; run it with `UPDATE_LEVELS_TABLE=1` to write this file.

Level 1.

## Properties every kind accepts

| Property | Type | Class | Since |
|---|---|---|---|
| `requires-ui` | int | decorative | 1 |
| `fallback` | nodes | decorative | 1 |
| `required` | flag | decorative | 1 |

## Kinds

| Kind | Since | Stands in | Most per tree | Needs a key | Children | When broken |
|---|---|---|---|---|---|---|
| `ts.stack` | 1 | content, view, inline | any | no | 0 to any | contexts: repair |
| `ts.group` | 1 | view | any | no | 1 to any | children: repair, contexts: refuse |
| `ts.divider` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.spacer` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.text` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.icon` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.badge` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.facts` | 1 | content, view, inline, stats | any | no | 0 to 0 | contexts: repair |
| `ts.progress` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.time` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.inline` | 1 | view, inline | 1 | yes | 1 to 1 | children: refuse, contexts: refuse, max-per-tree: refuse, needs-key: refuse |
| `ts.results` | 1 | results | 1 | no | 0 to any | contexts: refuse, max-per-tree: refuse |
| `ts.item` | 1 | view, results | any | yes | 0 to 0 | contexts: refuse, needs-key: repair |
| `ts.collection` | 1 | view | 1 | no | 0 to any | contexts: refuse, max-per-tree: refuse |
| `ts.empty` | 1 | view | any | no | 0 to 0 | contexts: refuse |
| `ts.status` | 1 | view | 1 | no | 0 to 0 | contexts: refuse, max-per-tree: refuse |
| `ts.split` | 1 | view | 1 | no | 2 to 2 | children: refuse, contexts: refuse, max-per-tree: refuse |
| `ts.detail` | 1 | view | 1 | no | 0 to 1 | children: refuse, contexts: refuse, max-per-tree: refuse |
| `ts.scroll` | 1 | view | any | yes | 1 to 1 | children: refuse, contexts: refuse, needs-key: refuse |
| `ts.code` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.markdown` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |
| `ts.image` | 1 | content, view, inline | any | no | 0 to 0 | contexts: repair |

### `ts.stack`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `axis` | text | no | vertical | vertical, horizontal | decorative | 1 |
| `gap` | text | no | small | none, small, medium, large | decorative | 1 |
| `align` | text | no | start | start, center, end, stretch | decorative | 1 |

### `ts.group`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `title` | text | yes |  |  | must-understand | 1 |

### `ts.text`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `text` | text | yes |  |  | must-understand | 1 |
| `style` | text | no | body | body, caption, title, display, mono | decorative | 1 |
| `tone` | text | no | normal | normal, muted, accent, success, warning, danger | decorative | 1 |
| `highlights` | ints | no |  |  | decorative | 1 |
| `max-lines` | int | no |  |  | decorative | 1 |

### `ts.icon`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `icon-kind` | text | yes |  | hero-icon, data-url, asset-icon, emoji, app-icon | must-understand | 1 |
| `icon` | text | yes |  |  | must-understand | 1 |
| `size` | text | no | regular | small, regular | decorative | 1 |
| `tone` | text | no | normal | normal, muted, accent, success, warning, danger | decorative | 1 |
| `label` | text | no |  |  | decorative | 1 |

### `ts.badge`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `label` | text | yes |  |  | must-understand | 1 |
| `tone` | text | no | normal | normal, muted, accent, success, warning, danger | decorative | 1 |

### `ts.facts`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `labels` | texts | yes |  |  | must-understand | 1 |
| `values` | texts | yes |  |  | must-understand | 1 |
| `kinds` | texts | no |  |  | decorative | 1 |

### `ts.progress`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `label` | text | yes |  |  | must-understand | 1 |
| `fraction` | float | no |  |  | decorative | 1 |

### `ts.time`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `unix-seconds` | int | yes |  |  | must-understand | 1 |
| `style` | text | no | relative | relative, date, date-time | decorative | 1 |

### `ts.inline`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `title` | text | yes |  |  | must-understand | 1 |
| `score` | int | no |  |  | decorative | 1 |
| `action.primary.label` | text | no |  |  | decorative | 1 |
| `action.primary.command` | text | no |  |  | decorative | 1 |
| `action.primary.destructive` | flag | no |  |  | decorative | 1 |
| `action.secondary.label` | text | no |  |  | decorative | 1 |
| `action.secondary.command` | text | no |  |  | decorative | 1 |
| `action.secondary.destructive` | flag | no |  |  | decorative | 1 |
| `action.copy.label` | text | no |  |  | decorative | 1 |
| `action.copy.command` | text | no |  |  | decorative | 1 |
| `action.copy.destructive` | flag | no |  |  | decorative | 1 |
| `action.reveal.label` | text | no |  |  | decorative | 1 |
| `action.reveal.command` | text | no |  |  | decorative | 1 |
| `action.reveal.destructive` | flag | no |  |  | decorative | 1 |
| `action.delete.label` | text | no |  |  | decorative | 1 |
| `action.delete.command` | text | no |  |  | decorative | 1 |
| `action.delete.destructive` | flag | no |  |  | decorative | 1 |
| `action.open-settings.label` | text | no |  |  | decorative | 1 |
| `action.open-settings.command` | text | no |  |  | decorative | 1 |
| `action.open-settings.destructive` | flag | no |  |  | decorative | 1 |

### `ts.item`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `title` | text | yes |  |  | must-understand | 1 |
| `subtitle` | text | no |  |  | decorative | 1 |
| `score` | int | no |  |  | decorative | 1 |
| `title-highlights` | ints | no |  |  | decorative | 1 |
| `subtitle-highlights` | ints | no |  |  | decorative | 1 |
| `keywords` | texts | no |  |  | decorative | 1 |
| `icon-kind` | text | no |  | hero-icon, data-url, asset-icon, emoji, app-icon | decorative | 1 |
| `icon` | text | no |  |  | decorative | 1 |
| `accessories` | nodes | no |  |  | decorative | 1 |
| `cell` | nodes | no |  |  | decorative | 1 |
| `action.primary.label` | text | no |  |  | decorative | 1 |
| `action.primary.command` | text | no |  |  | decorative | 1 |
| `action.primary.destructive` | flag | no |  |  | decorative | 1 |
| `action.secondary.label` | text | no |  |  | decorative | 1 |
| `action.secondary.command` | text | no |  |  | decorative | 1 |
| `action.secondary.destructive` | flag | no |  |  | decorative | 1 |
| `action.copy.label` | text | no |  |  | decorative | 1 |
| `action.copy.command` | text | no |  |  | decorative | 1 |
| `action.copy.destructive` | flag | no |  |  | decorative | 1 |
| `action.reveal.label` | text | no |  |  | decorative | 1 |
| `action.reveal.command` | text | no |  |  | decorative | 1 |
| `action.reveal.destructive` | flag | no |  |  | decorative | 1 |
| `action.delete.label` | text | no |  |  | decorative | 1 |
| `action.delete.command` | text | no |  |  | decorative | 1 |
| `action.delete.destructive` | flag | no |  |  | decorative | 1 |
| `action.open-settings.label` | text | no |  |  | decorative | 1 |
| `action.open-settings.command` | text | no |  |  | decorative | 1 |
| `action.open-settings.destructive` | flag | no |  |  | decorative | 1 |

### `ts.collection`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `label` | text | yes |  |  | must-understand | 1 |
| `layout` | text | no | rows | rows, grid | decorative | 1 |
| `initial` | text | no |  |  | decorative | 1 |
| `filter` | text | no | gadget | gadget, matcher | must-understand | 1 |
| `loading` | flag | no |  |  | decorative | 1 |
| `empty` | nodes | no |  |  | decorative | 1 |
| `section-titles` | texts | no |  |  | decorative | 1 |
| `section-firsts` | ints | no |  |  | decorative | 1 |
| `total` | int | no |  |  | must-understand | 1 |
| `offset` | int | no |  |  | must-understand | 1 |
| `selected-index` | int | no |  |  | decorative | 1 |
| `select-index` | int | no |  |  | decorative | 1 |
| `initial-index` | int | no |  |  | decorative | 1 |
| `row-size` | text | no | single | single, double, triple | decorative | 1 |
| `cell-size` | text | no | small | small, medium, large | decorative | 1 |
| `aspect` | text | no | square | square, landscape, portrait | decorative | 1 |
| `matcher-applied` | flag | no |  |  | must-understand | 1 |
| `no-matches` | flag | no |  |  | decorative | 1 |

### `ts.empty`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `title` | text | yes |  |  | must-understand | 1 |
| `description` | text | no |  |  | decorative | 1 |
| `icon-kind` | text | no |  | hero-icon, data-url, asset-icon, emoji, app-icon | decorative | 1 |
| `icon` | text | no |  |  | decorative | 1 |
| `action.primary.label` | text | no |  |  | decorative | 1 |
| `action.primary.command` | text | no |  |  | decorative | 1 |
| `action.primary.destructive` | flag | no |  |  | decorative | 1 |

### `ts.status`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `text` | text | yes |  |  | must-understand | 1 |

### `ts.split`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `share` | text | no | two-fifths | third, two-fifths, half | decorative | 1 |

### `ts.detail`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `for` | text | no |  |  | decorative | 1 |

### `ts.code`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `text` | text | yes |  |  | must-understand | 1 |
| `wrap` | flag | no |  |  | decorative | 1 |

### `ts.markdown`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `source` | text | yes |  |  | must-understand | 1 |

### `ts.image`

| Property | Type | Required | Default | Values | Class | Since |
|---|---|---|---|---|---|---|
| `source-kind` | text | yes |  | asset, key | must-understand | 1 |
| `source` | text | yes |  |  | must-understand | 1 |
| `alt` | text | no |  |  | decorative | 1 |
| `decorative` | flag | no |  |  | decorative | 1 |
| `fit` | text | no | contain | contain, cover | decorative | 1 |

## Records

Each record ends in `props`. The host reads the properties listed here and ignores the others.

| Record | Properties |
|---|---|
| `tree` | none |
| `view-request` | none |
| `view-info` | none |
| `collection-state` | none |
| `open-request` | none |
| `close-info` | none |
| `host-state` | none |
| `view-update` | none |
| `update-request` | none |
| `gadget-update` | none |
| `stats-request` | none |
| `timer` | none |
| `query-request` | none |
| `query-info` | none |
| `query-response` | none |
| `publish-outcome` | none |
| `http-request` | none |
| `http-response` | none |
| `command-options` | none |
| `command-result` | none |
| `file-metadata` | none |
| `cache-entry` | none |
| `frecency-item` | none |

## Extensions

This level knows no extension.

## Rules

| Rule | Outcome |
|---|---|
| `refusal/empty-table` | refuse |
| `refusal/too-many-nodes` | refuse |
| `refusal/too-much-text` | refuse |
| `refusal/key-too-long` | refuse |
| `refusal/kind-too-long` | refuse |
| `refusal/too-many-properties` | refuse |
| `refusal/list-too-long` | refuse |
| `refusal/too-many-list-elements` | refuse |
| `refusal/data-not-supported` | refuse |
| `refusal/tree-property-holds-nodes` | refuse |
| `refusal/index-out-of-range` | refuse |
| `refusal/shared-reference` | refuse |
| `refusal/backward-reference` | refuse |
| `refusal/orphan` | refuse |
| `refusal/too-deep` | refuse |
| `refusal/root-unusable` | refuse |
| `refusal/required-node-unusable` | refuse |
| `refusal/wrong-root` | refuse |
| `refusal/blank-title` | refuse |
| `refusal/missing-key` | refuse |
| `refusal/inline-content` | refuse |
| `refusal/later-step` | refuse |
| `refusal/misplaced-kind` | refuse |
| `refusal/action-in-content` | refuse |
| `refusal/action-too-large` | refuse |
| `refusal/action-not-encodable` | refuse |
| `refusal/missing-label` | refuse |
| `refusal/section-table` | refuse |
| `refusal/window` | refuse |
| `refusal/missing-alt` | refuse |
| `diagnostic/unknown-property` | repair |
| `diagnostic/wrong-property-type` | repair |
| `diagnostic/bad-property-value` | repair |
| `diagnostic/duplicate-property` | repair |
| `diagnostic/missing-property` | repair |
| `diagnostic/unknown-kind` | repair |
| `diagnostic/unusable-kind` | repair |
| `diagnostic/key-rejected` | repair |
| `diagnostic/duplicate-key` | repair |
| `diagnostic/children-cut` | repair |
| `diagnostic/text-cut` | repair |
| `diagnostic/highlights-dropped` | repair |
| `diagnostic/fraction-clamped` | repair |
| `diagnostic/time-out-of-range` | repair |
| `diagnostic/facts-mismatch` | repair |
| `diagnostic/facts-cut` | repair |
| `diagnostic/misplaced-kind` | repair |
| `diagnostic/action-too-large` | repair |
| `diagnostic/taller-than-frame` | repair |
| `diagnostic/view-only` | repair |
| `diagnostic/empty-section` | repair |
| `diagnostic/sections-merged` | repair |
| `diagnostic/empty-group` | repair |
| `diagnostic/unlabelled-icon` | notice |
| `diagnostic/tall-above-split` | notice |
| `diagnostic/state-key-taken` | repair |
| `diagnostic/unkeyed-state` | notice |
| `diagnostic/images-cut` | repair |
| `diagnostic/crowded-window` | repair |
