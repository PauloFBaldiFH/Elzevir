# The camera of the phone on the staff pages

> Status: v1, card `W7-19` of [doc 03](../../architecture/03-reconstruction-strategy.md). Class N2; it awaits N4, with real phones and the library's own labels.

A small library counts its shelves with whatever is at hand, and what is at hand is a phone. The staff pages already open on it. This adds a button that reads a barcode with its camera and one that takes the photograph of a cover. There is no app to install: the [phone app](phone-app.md) stays a separate draft.

Koha has no such button. Its inventory takes a file of barcodes or a barcode reader, and its cover tool takes a file.

## 1. Where it is

1. **Reading.** "Read with the camera" stands beside three fields: the search field of the staff header, which is on every staff page; the barcode of a live inventory ([inventory](../catalog/inventory.md), section 6); and the barcodes of the inventory by list.
2. **Photographing.** "Take a photo of the cover" stands beside the file field of an Instance's covers ([covers](../catalog/covers.md), item 4).
3. **Shown where it can serve.** The buttons are absent without scripts, and on a device with neither a camera nor a touch screen. A touch screen at an `http` address shows the reading button, which then explains (item 11).

## 2. Reading

4. **The camera is one more barcode reader.** A code read goes into the field and is sent as if a reader had typed it and pressed Enter. The page, its rules, and its answers are the same, and no rule of the library knows where the code came from. In the inventory by list the code becomes one more line. A barcode reader and typing go on working while the camera is open, and pass through none of this.
5. **It stays open** from one book to the next in an inventory, and in the header when the scope is an operation, such as Check-in. In a scope that searches, the first code leaves for the results and closes it.
6. **One reading for each book.** A code counts when two pictures in a row show it, because Code 39 and Codabar have no check digit. While it stays in front of the camera it counts once, and it counts again after one and a half seconds out of sight. The panel says the code read, and the phone vibrates where it can.
7. **Who finds the code.** The browser, when its own reader knows every kind of item 8. Otherwise the page sends one picture at a time, at most 1,280 pixels long, to `POST /equipe/camera/codigo`, and the server finds it with `rxing`, the free reader the phone app uses. Safari and Firefox take this second way. The page security policy does not change: a reader inside the page would have asked it to allow WebAssembly.
8. **The kinds read:** EAN-13, EAN-8, UPC-A, Code 39, Code 128, and Codabar, lying across the picture or along it. Industrial and COOP 2 of 5, which the [label designs](../catalog/labels.md) offer, are not read: a label cut by the edge of the picture could give another number.
9. **The picture is not kept**, by the page or by the server, and is not written to any log. It never leaves the library's own server. The route asks for a staff session.
10. **Limits.** A picture has at most 1 MiB and 1,920 pixels on a side, checked before it is opened. The server searches two at a time and the others wait, so that phones do not slow the desk. Another kind of file is refused.

## 3. When it does not open

11. **An `http` address.** Browsers give the camera only to a page at a secure address. The panel says so, says what to do, and says that the barcode reader works as always. `localhost` counts as secure.
12. **Other reasons**, each with its own words: the person or the browser refused, there is no camera, and the camera did not open or was taken by another program. When the server does not answer, the panel says so and tries again. When the session ended, it says so and closes the camera.
13. **It closes by itself** when the page goes out of sight or changes to one without the field, so that nothing films from a pocket.
14. **The phone's keyboard stays closed** while the camera is open, though the field keeps the focus, and comes back afterwards.

## 4. The photograph of a cover

15. The button opens **the phone's own camera**, which focuses better than a page can and opens at an `http` address too. The photograph is made small in the browser, by the way the capture station does it, so a photograph of 12 megapixels fits the limit of 5 MiB. The page shows it, and "Add cover" sends it by the form that exists, with its rules and refusals.
16. On a computer there is no such button: the file field serves.

## 5. Proof

- `elzevir-app`, `barcode_picture`: each kind of label straight, turned, and out of focus; a picture with none; and what is refused.
- `elzevir`, `covers_pages.rs`: the route with and without a session, with another type, and with a picture too large; and the buttons on the three pages.
- `e2e/camera.mjs`, with a film of barcodes in the place of the camera: a live inventory, the inventory by list, a search, a check-in with two books, the refusal by the browser, an `http` address, and the photograph of a cover.
- **Not proven:** real phones, with their light and focus.
