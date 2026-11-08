async function cropSurface({ x, y, width, height, scale, format, quality }) {
  if (x < 0 || y < 0 || x + width > this.width + 1 || y + height > this.height + 1) {
    throw new Error("The screen was not visible in the captured window");
  }
  const canvas = new OffscreenCanvas(
    Math.max(1, Math.round(width * scale * this.deviceScale)),
    Math.max(1, Math.round(height * scale * this.deviceScale)),
  );
  const context = canvas.getContext("2d");
  const sourceScaleX = this.bitmap.width / this.width;
  const sourceScaleY = this.bitmap.height / this.height;
  context.drawImage(
    this.bitmap, x * sourceScaleX, y * sourceScaleY, width * sourceScaleX, height * sourceScaleY,
    0, 0, canvas.width, canvas.height,
  );
  const blob = await canvas.convertToBlob({ type: format, quality });
  return await new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result.slice(reader.result.indexOf(",") + 1));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}
