import { readFileSync } from "node:fs"
import { cleanup } from "@testing-library/react"
import { afterEach } from "vitest"
import { initSync } from "../src/core-pkg/domain.js"

declare global {
  var __UI_SDK_STRICT__: boolean | undefined
}
globalThis.__UI_SDK_STRICT__ = true

initSync({ module: readFileSync(`${import.meta.dirname}/../src/core-pkg/domain_bg.wasm`) })

HTMLElement.prototype.showPopover = function () {}
HTMLElement.prototype.hidePopover = function () {}
Element.prototype.getAnimations = () => []
Element.prototype.animate = () => ({ finished: Promise.resolve(), cancel() {}, finish() {}, pause() {}, play() {}, addEventListener() {}, removeEventListener() {} }) as unknown as Animation
Element.prototype.scrollIntoView = function () {}
Element.prototype.checkVisibility = () => true
Element.prototype.getClientRects = () => [] as unknown as DOMRectList
document.elementFromPoint = () => null
document.elementsFromPoint = () => []
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
}
document.head.append(Object.assign(document.createElement("style"), { textContent: "[popover] { display: block !important }" }))

afterEach(() => {
  cleanup()
  history.replaceState(null, "", "/")
})
