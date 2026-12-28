const english = {
  title: "Sign in to Trinday",
  google: "Sign in with Google",
  note: "Google only tells us your name and email address, nothing from your calendars.",
  failed: "Signing in did not work",
  again: "It was cancelled or took too long. Please go back to Trinday and sign in again.",
  back: "Open Trinday in the browser",
  disabled: "This account is disabled.",
  lost: "Please start signing in from Trinday.",
  or: "or",
  email: "Email address",
  send: "Send me a link to sign in",
  sent: "Check your inbox",
  sentTo: "We sent a link to",
  onlyKnown: "If there is an account with this address, a link is on its way to",
  sentNote: "Open it in this browser. It works for ten minutes. Nothing there? Look into your spam folder too.",
  other: "Back",
  opening: "Signing you in …",
  unopened: "This link does not work",
  wrongBrowser: "The link works for ten minutes, only once and only in the browser where you asked for it. Ask for a new one there.",
  invalid: "Please check the email address.",
  tooMany: "That was too often. Please try again in ten minutes.",
  unavailable: "That did not work. Please try again.",
  agree: "By signing in you agree to the Trinday terms.",
  newAgree: "By signing up you agree to the Trinday terms.",
  terms: "Read the terms",
  privacy: "Privacy",
  imprint: "Imprint",
  noAccount: "No account yet?",
  register: "Sign up",
  newTitle: "Create an account",
  newGoogle: "Sign up with Google",
  newSend: "Send me a link to start",
  newNote: "Free for you and your family. No credit card needed.",
  hasAccount: "Already have an account?",
  signIn: "Sign in",
  busy: "Busy",
  picture: "One day in several calendars. What is in one of them shows as busy in the others.",
  pitch: "Add it once. Blocked everywhere.",
  pitchText: "Connect two calendars. What is in one takes the time in the other. Nobody there learns more than “Busy”.",
  calendars: [["Family", "iCloud"], ["Work", "Google"], ["Client", "Microsoft 365"]],
  events: ["Pick up the kids", "Presentation", "Sprint planning"],
};
const german = {
  disabled: "Dieses Konto ist gesperrt.",
  lost: "Bitte beginne die Anmeldung in Trinday.",
  onlyKnown: "Gibt es ein Konto mit dieser Adresse, kommt gleich ein Link an",
  unopened: "Dieser Link geht nicht",
  invalid: "Bitte prüf die E-Mail-Adresse.",
  tooMany: "Das war zu oft. Bitte versuch es in zehn Minuten noch einmal.",
  unavailable: "Das hat nicht geklappt. Bitte versuch es noch einmal.",
  title: "Bei Trinday anmelden",
  google: "Mit Google anmelden",
  send: "Link zum Anmelden schicken",
  note: "Wir erfahren von Google nur deinen Namen und deine E-⁠Mail-Adresse, nichts aus deinen Kalendern.",
  agree: "Mit der Anmeldung stimmst du den AGB von Trinday zu.",
  newAgree: "Mit der Registrierung stimmst du den AGB von Trinday zu.",
  noAccount: "Noch kein Konto?",
  register: "Registrieren",
  newTitle: "Konto anlegen",
  newGoogle: "Mit Google registrieren",
  newSend: "Link zum Loslegen schicken",
  newNote: "Kostenlos für dich und deine Familie. Keine Kreditkarte nötig.",
  hasAccount: "Schon ein Konto?",
  signIn: "Anmelden",
  busy: "Belegt",
  picture: "Ein Tag in mehreren Kalendern. Was in einem steht, ist in den anderen belegt.",
  pitch: "Ein Eintrag. Überall geblockt.",
  pitchText: "Verbinde zwei Kalender. Was in dem einen steht, belegt die Zeit im anderen. Mehr als „Belegt“ erfährt dort niemand.",
  calendars: [["Familie", "iCloud"], ["Arbeit", "Google"], ["Kunde", "Microsoft 365"]],
  events: ["Kids abholen", "Präsentation", "Sprint-Planung"],
};
const isGerman = navigator.language.toLowerCase().startsWith("de");
if (!isGerman) {
  document.documentElement.lang = "en";
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = english[element.dataset.text];
}
const find = (id) => document.getElementById(id);
const words = isGerman ? german : english;
// Other servers have terms and an imprint of their own.
if (location.hostname === "auth.trinday.com") {
  find("legal").hidden = false;
  if (!isGerman) find("legal").querySelector("a").href = "https://trinday.com/en/privacy/";
  const terms = find("terms");
  if (terms) {
    terms.hidden = false;
    if (!isGerman) terms.querySelector("a").href = "https://trinday.com/en/terms/";
  }
}

/** An element with a class and either a text or children. */
const make = (tag, name, ...content) => {
  const element = document.createElement(tag);
  element.className = name;
  element.append(...content);
  return element;
};
// The same day in three calendars. Each event takes its time in the others too.
const kinds = ["family", "work", "client"];
const times = ["15:00–16:30", "9:30–11:00", "12:00–13:30"];
const hours = make("div", "hours", ...[8, 10, 12, 14, 16].map((hour) => make("span", "", `${hour}:00`)));
const calendars = kinds.map((own, i) => {
  const [name, account] = words.calendars[i];
  const events = kinds.map((kind, n) => (kind === own ? make("div", `event ${kind}`, make("b", "", words.events[n]), times[n]) : make("div", `event ${kind} busy`, make("b", "", words.busy))));
  return make("div", `calendar of-${own}`, make("b", "", name), make("small", "", account), make("div", "day", ...events));
});
const picture = make("div", "picture", hours, ...calendars);
picture.role = "img";
picture.ariaLabel = words.picture;
const pitch = make("div", "pitch", make("h2", "", words.pitch), make("p", "", words.pitchText));
document.body.append(make("aside", "", pitch, picture));

const google = find("google");
if (google) {
  const request = new URLSearchParams(location.search);
  const complain = (what) => {
    find("problem").textContent = what ? words[what] : "";
    find("problem").hidden = !what;
  };
  let open = true;
  let links = true;
  // Signing up is the same as signing in for the first time. Only the words differ.
  const isNew = () => location.hash === "#new";
  const describe = () => {
    const fresh = isNew();
    document.documentElement.classList.toggle("new", fresh);
    const texts = fresh ? ["newTitle", "newGoogle", "newSend", "newNote", "newAgree", "hasAccount", "signIn"] : ["title", "google", "send", "note", "agree", "noAccount", "register"];
    ["title", "with", "send", "note", "agree", "ask", "turn"].forEach((id, i) => { find(id).textContent = words[texts[i]]; });
    find("turn").href = fresh ? "#" : "#new";
    // Without open registration a new address would wait for its link in vain.
    find("mail").hidden = !links || (fresh && !open);
  };
  // The app marks the attempt when someone comes to sign up.
  if (request.get("state")?.endsWith("-new") && !location.hash) history.replaceState(null, "", "#new");
  describe();
  if (request.has("login_error")) complain("disabled");
  // The service checks all of this again, so it only has to be passed on.
  if (request.has("client_id") && request.has("redirect_uri")) {
    google.href = `/realms/trinday/broker/google/login?${request}`;
    // Only a server with a mailbox can send links.
    fetch("/signin/link")
      .then((answer) => (answer.ok ? answer.json() : Promise.reject()))
      .then((answer) => {
        open = answer.open;
        // The answer never tells whether there is an account, so the page has to say it like this.
        if (!open) find("sent").querySelector("[data-text=sentTo]").textContent = words.onlyKnown;
      })
      .catch(() => { links = false; })
      .then(describe);
  }
  else {
    google.hidden = true;
    links = false;
    describe();
    if (!request.has("login_error")) complain("lost");
  }
  const show = (sent) => {
    find("login").hidden = sent;
    find("sent").hidden = !sent;
  };
  addEventListener("hashchange", () => {
    show(false);
    complain();
    describe();
    find("title").focus();
  });
  let sending = false;
  find("mail").addEventListener("submit", async (event) => {
    event.preventDefault();
    if (sending) return;
    sending = true;
    complain();
    const email = find("email").value.trim();
    try {
      const body = JSON.stringify({ email, lang: isGerman ? "de" : "en" });
      const { status } = await fetch("/signin/link", { method: "POST", headers: { "content-type": "application/json" }, body });
      if (status === 202) {
        find("address").textContent = email;
        show(true);
        find("sent").querySelector("h1").focus();
      } else complain({ 404: "lost", 422: "invalid", 429: "tooMany" }[status] ?? "unavailable");
    } catch {
      complain("unavailable");
    }
    sending = false;
  });
  find("back").addEventListener("click", () => {
    show(false);
    find("email").focus();
  });
}
if (find("link")) {
  const failed = () => {
    find("state").textContent = words.unopened;
    find("why").hidden = find("again").hidden = false;
  };
  const query = location.search;
  // The link stays in no history.
  history.replaceState(null, "", location.pathname);
  fetch(`/realms/trinday/login-actions/verify-magic-link${query}`)
    .then((answer) => (answer.ok ? answer.json() : Promise.reject()))
    .then(({ url }) => (url ? location.replace(url) : failed()))
    .catch(failed);
}
