# Phone app

**Status:** draft. The app is in [`elzevir-mobile/`](../../../elzevir-mobile/README.md).
The staff routes it needs are proposed here and do not exist on the server.

## In one sentence

A phone in the hands of the staff opens the library's own pages and does what a
page cannot do over plain `http`: read barcodes with the camera, and keep
inventory readings when the Wi-Fi drops between the shelves.

The app holds no library rule. The server decides what an item is, who may
change it and whether a reading counts.

## Behavior

1. **Connection.** The person types the address of the server, an access key and,
   if wanted, the branch number. Only `http` and `https` addresses are taken. The
   test reads the public contract, `GET /api/v1/openapi.json`, without the key. It
   says how long the server took, whether it is an Elzevir server, and which of
   the three features below it does not offer.
2. **The key is never written to the phone.** It stays in memory and is typed again
   when the app opens. A key saved by the first version is erased from its file.
3. **The library's pages** open in the app: the staff area or the public catalog.
   Every page of the server carries a button that comes back to the app. Those
   pages cannot call the app's commands.
4. **Cover.** The camera or the keyboard gives the barcode, and the server the item.
   The photograph is shown before it is sent. It is turned upright by its EXIF
   note, shrunk to fit 900 × 1350, and written as JPEG.
5. **Inventory.** The camera reads one item after another until the person stops it.
   A new item gives a high beep and a short vibration. An item already on the list
   gives a low beep and is not added. Each line shows the barcode, the hour and the
   shelf, and can be taken off.
6. **The list is a file on the phone**, written whole on each reading. Each reading has
   its own key, so the server can tell a repeated send from a new reading.
7. **Sending** takes off the list only the readings that were sent, and only when the
   server accounts for all of them. Items read meanwhile stay. A failure keeps
   everything.
8. **A damaged list file** is renamed, never erased, and the person is told its new
   name.
9. **Barcodes read:** EAN-13, EAN-8, UPC-A, Code 39, Code 128 and Codabar, across or
   along the picture. The reading happens in the app, with
   [`rxing`](https://crates.io/crates/rxing) (Apache-2.0), and no picture leaves the
   phone. A code counts when two pictures in a row agree, because Code 39 and
   Codabar have no check digit. A book left in front of the camera counts once.
10. Text is in English and pt-BR, by the language of the phone. The page can be
    zoomed.

## Proposed routes

All take `Authorization: Bearer <key>`. A key for staff does not exist yet: its
permissions, how it is made and how it is ended need their own specification.

| Route | Sends | Answers |
| --- | --- | --- |
| `GET /api/v1/items/barcode/{barcode}` | | `record_id`, `barcode`, `title`, `author`, `call_number`, `status` |
| `POST /api/v1/records/{id}/cover` | multipart, part `file`, JPEG | any success |
| `POST /api/v1/inventory/batch` | `unit_id`, `scans` (`idempotency_key`, `barcode`, `scanned_at`, `shelf_location`) | `accepted`, `duplicates` |

`accepted` and `duplicates` together count every reading of the batch. An unknown
item and a missing route both answer 404; the app reads the contract to tell them
apart, so a new route must be listed there.

## Out of scope

- Any change to the server.
- Cropping the photograph.
- Lending, returning, or anything that needs an answer from the library's rules
  while offline.
- Asking for the local network permission of Android 17 (`ACCESS_LOCAL_NETWORK`).
  Until the app asks, the person allows it in the phone's settings.
- iPhone: the code allows it, and nobody has built it.

## Tests

- Rust, in `elzevir-mobile/src-tauri`: the list (a reading during a send, a failed
  and a partial send, two sends at once, a damaged file, the first version's file),
  the photograph (turned, shrunk, refused), the connection (the key never written,
  addresses refused, a code that tries to change the route), and the requests
  against a local server, one of them with the contract Elzevir publishes.
- Rust, in `elzevir-mobile/src`: each kind of barcode drawn straight, turned and blurred,
  a picture without one, and when a code counts as a reading.
- `e2e/phone-app.mjs`: the screens in a browser, with a film of barcodes in the place of
  the camera.
