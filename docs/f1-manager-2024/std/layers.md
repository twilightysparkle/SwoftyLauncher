---
title: Layers
description: A layer changes another addon's record without touching its files. Layers merge field by field on top of the record, in load order, and never delete.
---

# Layers

A layer changes another addon's record without touching its files. It names the record by its full id and gives only the fields it changes:

```json [registry/bahrain-50.json]
{
  "records": [
    {
      "registry": "track",
      "layer": "twilight.f1m-bahrain-reverse/bahrain-reverse",
      "data": { "laps": 50, "name": "Bahrain Reverse Sprint" }
    }
  ]
}
```

With Bahrain Reverse and this addon on, the track is Bahrain Reverse as its author made it, with 50 laps and the new name.

- A layer has `layer` in place of `key`: the full id, `<addon id>/<key>`, of the record it changes.
- The fields merge one by one on top of the record. An object merges into the record's object, field by field; any other value, a list too, replaces the record's value.
- Layers apply in load order, the Library's order: a layer lower in the Library applies after one above it.
- A layer never deletes a record or a field: `null` deletes nothing. To take a stock element away, add a [`ui.element`](/f1-manager-2024/registries/ui-element) record with `mode: "hide"`.
- The merged record must still pass its registry's schema, or the layer is left out.
- Layers apply after every record, and to the record that won its [conflict](./conflicts).
- A layer is left out with a warning when its record isn't there: the addon is off, or has no such record.

```text
yourname.bahrain-50: registry/bahrain-50.json: the track layer on twilight.f1m-bahrain-reverse/bahrain-reverse is left out: no addon on has that record
yourname.bahrain-50: registry/bahrain-50.json: the track layer on twilight.f1m-bahrain-reverse/bahrain-reverse is left out: with it, laps is -1, less than 1
```

<!-- TODO(docs): from the build lane's build/records.rs and build/schema.rs (cdd295669). "Layers apply ... to the record that won" and the "laps ... less than 1" line depend on the track schema; check both when the track lane's schema lands. -->
