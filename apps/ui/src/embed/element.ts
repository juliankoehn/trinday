/**
 * <trinday-booking page="handle"> or page="handle/type", with button="…" as a button that opens it.
 * Small on purpose: everything else is loaded once it is needed.
 */
class Booking extends HTMLElement {
  static observedAttributes = ["page", "button"]
  #stop?: () => void
  #turn = 0

  connectedCallback() {
    void this.#show()
  }
  disconnectedCallback() {
    // Frameworks move elements by taking them out and putting them back.
    queueMicrotask(() => this.isConnected || this.#end())
  }
  attributeChangedCallback() {
    if (this.isConnected && (this.#stop || this.#turn)) {
      this.#end()
      void this.#show()
    }
  }
  #end() {
    this.#turn++
    this.#stop?.()
    this.#stop = undefined
  }
  async #show() {
    const page = this.getAttribute("page")?.replace(/^\/+|\/+$/g, "")
    if (this.#stop || !page) return
    const turn = ++this.#turn
    const { mount } = await import("./mount")
    if (turn !== this.#turn || !this.isConnected) return
    const root = this.shadowRoot ?? this.attachShadow({ mode: "open" })
    this.#stop = mount(root, new URL(import.meta.url).origin, page, this.getAttribute("button")?.trim() || undefined)
  }
}
if (!customElements.get("trinday-booking")) customElements.define("trinday-booking", Booking)
