async function captureSurface(data, viewport) {
  const matches = () => innerWidth === viewport.width && innerHeight === viewport.height &&
    devicePixelRatio === viewport.deviceScale;
  if (!matches()) throw new Error("The window changed size during capture; try again");
  const bytes = Uint8Array.from(atob(data), (character) => character.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
  if (!matches()) {
    bitmap.close();
    throw new Error("The window changed size during capture; try again");
  }
  return { bitmap, ...viewport };
}
