# Text of the phone app. The web interface has its own translations.
app-title = Elzevir on the phone
ready = Ready.

tab-connection = Connection
tab-web = Library
tab-cover = Cover
tab-inventory = Inventory

connection-title = Connection to the server
connection-address = Server address
connection-key = Access key
connection-key-note = The key is not kept on the phone. Type it again when you open the app.
connection-branch = Branch number (optional)
connection-save = Save and test
connection-plain = This address has no encryption (http). Use it only on the library's own network.
connection-testing = Testing the connection…
connection-done = Connected in { $ms } ms.
connection-partial = Connected in { $ms } ms. This server does not offer these to the app yet: { $missing }.
feature-lookup = finding an item by barcode
feature-cover = sending a cover
feature-inventory = sending the inventory

web-title = Open Elzevir
web-note = To come back, touch the button at the bottom of the page.
web-catalog = Open the public catalog
web-staff = Open the staff area
web-opening = Opening…
web-back = ← Back to the app

cover-title = Cover by barcode
cover-code = Barcode of the item
cover-find = Find the item
cover-finding = Finding the item…
cover-found = Found: { $title }
cover-item = Barcode { $barcode } · { $status }
cover-photo = Photograph the cover
cover-preview = Cover to send
cover-send = Send the cover
cover-sending = Sending the cover…
cover-sent = Cover sent.
cover-photo-failed = The photograph could not be read. Take it again.

inventory-title = Inventory in a batch
inventory-shelf = Shelf (optional)
inventory-code = Barcode of the item
inventory-add = Add to the list
inventory-send = Send the list ({ $count })
inventory-sending = Sending the list. You can go on reading.
inventory-sent = List sent: { $accepted } recorded, { $duplicates } the server already had.
inventory-added = { $barcode } added. { $count } on the list.
inventory-repeated = { $barcode } is already on the list.
inventory-removed = { $barcode } taken off the list.
inventory-remove = Remove
inventory-remove-one = Remove { $barcode } from the list
inventory-empty = No readings waiting.

camera-read = Read with the camera
camera-stop = Stop the camera
camera-aim = Point the camera at the barcode.
camera-failed = The camera could not be opened. Close other apps that use it and try again.
camera-denied = The camera is not allowed. Allow it for this app in the phone's settings.

error-invalid-address = The server address is not valid. It looks like http://192.168.0.10:7398.
error-unreachable = No answer from the server. Check the address and the Wi-Fi.
error-too-slow = The server took too long to answer. Try again.
error-not-elzevir = There is no Elzevir server at this address.
error-not-offered = This Elzevir server does not offer this to the app yet.
error-not-found = Nothing was found with this code.
error-access-refused = The server refused the access key. Check it in Connection.
error-server = The server answered with error { $status }.
error-unexpected-answer = The server gave an answer the app does not understand.
error-empty-barcode = Type or read a barcode.
error-unreadable-image = The photograph could not be opened. Take it again.
error-image-too-large = The photograph is too large. Take it with a lower resolution.
error-queue-damaged = The inventory list was damaged and could not be read. The file was kept as { $file }, and a new list was started.
error-storage = The phone could not save the file: { $reason }
error-already-sending = The list is already being sent.
error-unconfirmed = The server confirmed { $confirmed } of { $sent } readings.
error-other = Something failed: { $reason }
error-kept = { $reason } The list is still on the phone.
