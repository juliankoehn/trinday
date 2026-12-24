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
};
const german = { disabled: "Dieses Konto ist gesperrt.", lost: "Bitte beginne die Anmeldung in Trinday.", onlyKnown: "Gibt es ein Konto mit dieser Adresse, kommt gleich ein Link an", unopened: "Dieser Link geht nicht", invalid: "Bitte prüf die E-Mail-Adresse.", tooMany: "Das war zu oft. Bitte versuch es in zehn Minuten noch einmal.", unavailable: "Das hat nicht geklappt. Bitte versuch es noch einmal." };
const isGerman = navigator.language.toLowerCase().startsWith("de");
if (!isGerman) {
  document.documentElement.lang = "en";
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = english[element.dataset.text];
}
const find = (id) => document.getElementById(id);
const words = isGerman ? german : english;
const google = find("google");
if (google) {
  const request = new URLSearchParams(location.search);
  const complain = (what) => {
    find("problem").textContent = what ? words[what] : "";
    find("problem").hidden = !what;
  };
  if (request.has("login_error")) complain("disabled");
  // The service checks all of this again, so it only has to be passed on.
  if (request.has("client_id") && request.has("redirect_uri")) {
    google.href = `/realms/trinday/broker/google/login?${request}`;
    // Only a server with a mailbox can send links.
    fetch("/signin/link")
      .then((answer) => (answer.ok ? answer.json() : Promise.reject()))
      .then(({ open }) => {
        find("mail").hidden = false;
        // The answer never tells whether there is an account, so the page has to say it like this.
        if (!open) find("sent").querySelector("[data-text=sentTo]").textContent = words.onlyKnown;
      })
      .catch(() => {});
  }
  else {
    google.hidden = true;
    if (!request.has("login_error")) complain("lost");
  }
  const show = (sent) => {
    find("login").hidden = sent;
    find("sent").hidden = !sent;
  };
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
