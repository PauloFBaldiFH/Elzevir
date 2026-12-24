// SPDX-License-Identifier: GPL-3.0-or-later
// Photographs as a phone takes them, made small enough for the server before they leave
// the browser (docs/specs/catalog/ai-proposals.md, "Photographs from a phone").

const PER_PHOTO = 2 * 1024 * 1024;
const TOGETHER = 2 * PER_PHOTO;
const SIDE = 3072;
const PIXELS = 4_000_000;

async function smaller(photo, bytes) {
  let image;
  try {
    // Drawn as the camera says it was held.
    image = await createImageBitmap(photo, { imageOrientation: "from-image" });
    const { width, height } = image;
    const scale = Math.min(1, SIDE / Math.max(width, height), Math.sqrt(PIXELS / (width * height)));
    if (scale === 1 && photo.size <= bytes) return photo;
    const canvas = document.createElement("canvas");
    canvas.width = Math.floor(width * scale);
    canvas.height = Math.floor(height * scale);
    const context = canvas.getContext("2d");
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    for (const quality of [0.85, 0.7, 0.5]) {
      const blob = await new Promise((done) => { canvas.toBlob(done, "image/jpeg", quality); });
      if (blob && blob.size <= bytes) return new File([blob], "page.jpg", { type: "image/jpeg" });
    }
  } catch {
    // What the browser cannot open goes as it is, and the server says what is wrong with it.
  } finally {
    image?.close();
  }
  return photo;
}

/** The photographs of one reading within the limits of the server, in the same order. */
export async function fitPhotos(files) {
  const fitted = [];
  const bytes = Math.min(PER_PHOTO, Math.floor(TOGETHER / Math.max(1, files.length)));
  // One at a time: an open photograph takes tens of megabytes of memory.
  for (const photo of files) fitted.push(await smaller(photo, bytes));
  return fitted;
}

const ready = new WeakSet();
document.addEventListener("submit", async (event) => {
  const form = event.target;
  const input = form.querySelector("input[type=file][data-photos]");
  if (!input || ready.delete(form)) return;
  event.preventDefault();
  if (form.hasAttribute("aria-busy")) return;
  const count = input.files.length;
  // Too many to send: the server refuses them, so none is opened here.
  if (count <= 3) {
    form.setAttribute("aria-busy", "true");
    const fitted = new DataTransfer();
    for (const photo of await fitPhotos([...input.files])) fitted.items.add(photo);
    input.files = fitted.files;
    form.removeAttribute("aria-busy");
  }
  ready.add(form);
  form.requestSubmit(event.submitter);
});
