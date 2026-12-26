/** The most pixels of each. Twice of what is shown, for sharp screens. */
const SIZES = { logo: [416, 112], cover: [1600, 600] } as const
export type Picture = keyof typeof SIZES

const read = (file: Blob) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as string)
    reader.onerror = reject
    reader.readAsDataURL(file)
  })

/** The image in base64, small enough to send. What is in the file besides, like where a photo was taken, stays here. */
export async function shrink(file: File, picture: Picture): Promise<string> {
  const image = new Image()
  image.src = await read(file)
  await image.decode()
  // Some drawings have no size of their own.
  const [width, height] = [image.naturalWidth || SIZES[picture][0], image.naturalHeight || SIZES[picture][1]]
  const [most, high] = SIZES[picture]
  const vector = file.type === "image/svg+xml"
  // A cover is cut at the sides or above, so it only has to be large enough.
  const fit = picture === "logo" ? Math.min(most / width, high / height) : Math.max(most / width, high / height)
  const scale = vector ? fit : Math.min(1, fit)
  const canvas = document.createElement("canvas")
  canvas.width = Math.max(1, Math.round(picture === "logo" ? width * scale : Math.min(most, width * scale)))
  canvas.height = Math.max(1, Math.round(picture === "logo" ? height * scale : Math.min(high, height * scale)))
  const context = canvas.getContext("2d")!
  if (picture === "cover") {
    context.fillStyle = "#fff"
    context.fillRect(0, 0, canvas.width, canvas.height)
  }
  const [drawnWidth, drawnHeight] = [width * scale, height * scale]
  context.drawImage(image, (canvas.width - drawnWidth) / 2, (canvas.height - drawnHeight) / 2, drawnWidth, drawnHeight)
  return (picture === "logo" ? canvas.toDataURL("image/png") : canvas.toDataURL("image/jpeg", 0.82)).split(",")[1]
}
