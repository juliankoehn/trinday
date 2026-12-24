/** The size that Facebook, LinkedIn, X, WhatsApp and Slack show in full. */
export const WIDTH = 1200, HEIGHT = 630
/** What the preview of a page says. */
export const headline = (t, key) => (key === "home" ? t.pages.home.hero.title : t.pages[key].title).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim()
