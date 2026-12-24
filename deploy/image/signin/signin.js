const english = {
  title: "Sign in to Trinday",
  google: "Sign in with Google",
  note: "Google only tells us your name and email address, nothing from your calendars.",
  failed: "Signing in did not work",
  again: "It was cancelled or took too long. Please go back to Trinday and sign in again.",
  back: "Open Trinday in the browser",
  disabled: "This account is disabled.",
  lost: "Please start signing in from Trinday.",
};
const german = { disabled: "Dieses Konto ist gesperrt.", lost: "Bitte beginne die Anmeldung in Trinday." };
const isGerman = navigator.language.toLowerCase().startsWith("de");
if (!isGerman) {
  document.documentElement.lang = "en";
  for (const element of document.querySelectorAll("[data-text]")) element.textContent = english[element.dataset.text];
}
const google = document.querySelector("#google");
if (google) {
  const request = new URLSearchParams(location.search);
  const complain = (what) => {
    const problem = document.querySelector("#problem");
    problem.textContent = (isGerman ? german : english)[what];
    problem.hidden = false;
  };
  if (request.has("login_error")) complain("disabled");
  // The service checks all of this again, so it only has to be passed on.
  if (request.has("client_id") && request.has("redirect_uri")) google.href = `/realms/trinday/broker/google/login?${request}`;
  else {
    google.hidden = true;
    if (!request.has("login_error")) complain("lost");
  }
}
