// La page d'infra : ce que lookout lit de la machine, et les accès que portier tient.
// Tout ce qui vient de la machine est posé comme du texte, jamais comme du HTML.
"use strict";

const $ = (id) => document.getElementById(id);

/** Un élément : `el("p", {class: "doux"}, "texte", autreElement)`. Les enfants nuls sont ignorés. */
function el(nom, attributs, ...enfants) {
  const e = document.createElement(nom);
  for (const [cle, valeur] of Object.entries(attributs || {})) {
    if (valeur === null || valeur === undefined || valeur === false) continue;
    if (cle === "class") e.className = valeur;
    else if (cle.startsWith("on")) e.addEventListener(cle.slice(2), valeur);
    else e.setAttribute(cle, valeur === true ? "" : valeur);
  }
  e.append(...noeuds(enfants));
  return e;
}

/** Des enfants, à plat : les listes sont dépliées, ce qui est nul ou faux est ignoré, le reste devient du texte. */
function noeuds(enfants) {
  return enfants.flat(Infinity).filter((x) => x !== null && x !== undefined && x !== false && x !== "").map((x) => (x instanceof Node ? x : document.createTextNode(String(x))));
}

/** Remplace le contenu d'un élément. */
const remplir = (e, ...enfants) => e.replaceChildren(...noeuds(enfants));

const pluriel = (n, un, plusieurs) => `${n} ${n > 1 ? plusieurs || un + "s" : un}`;

/** « il y a 3 h », avec la date exacte au survol. `null` si ce n'est pas une date. */
function ilYA(texte, prefixe) {
  const instant = texte ? Date.parse(texte) : NaN;
  if (Number.isNaN(instant)) return null;
  const s = Math.max(0, (Date.now() - instant) / 1000);
  const duree = s < 90 ? "un instant" : s < 5400 ? `${Math.round(s / 60)} min` : s < 129600 ? `${Math.round(s / 3600)} h` : `${Math.round(s / 86400)} j`;
  return el("span", { title: new Date(instant).toLocaleString("fr-FR") }, `${prefixe} ${duree}`);
}

const ACCES = {
  protegee: ["protégée", true, "Il faut être invité pour y entrer."],
  ouverte: ["ouverte à tous", true, "Tout le monde y entre, sans connexion."],
  portail: ["portail", false, "C'est le portail de portier : il fait sa propre connexion."],
  "sans-portier": ["sans portier", false, "Cette adresse ne passe pas par portier."],
  inconnu: ["accès inconnu", false, "portier n'a pas pu être lu."],
};
const EXPOSITION = { tailnet: "tailnet", public: "internet", local: "cette machine seulement" };
const ETAT = { "en-marche": ["en marche", "ok"], arretee: ["arrêtée", ""], "en-echec": ["en échec", "alerte"], redemarre: ["redémarre", "alerte"] };

const etat = (texte, ton) => el("span", { class: `etat ${ton || ""}` }, texte);

let page = null;

// --- Les lignes --------------------------------------------------------------------------------

function ligneAdresse(a) {
  const [libelle, net, sens] = ACCES[a.acces] || [a.acces, false, ""];
  const portier = a.portier || {};
  const reglable = page.peut_regler && a.hote && (a.acces === "protegee" || a.acces === "ouverte");
  const invites = a.acces === "protegee" && typeof portier.invites === "number"
    ? (portier.invites === 0 ? "aucun compte invité" : pluriel(portier.invites, "compte invité", "comptes invités")) + (portier.invitations ? `, ${pluriel(portier.invitations, "invitation")} en cours` : "")
    : null;
  return el("li", { class: "rang" },
    el("div", {},
      a.hote ? el("a", { class: "fort", href: `https://${a.hote}`, target: "_blank", rel: "noopener noreferrer" }, a.hote) : el("code", { title: "Cette route n'a pas de nom d'hôte : voici sa règle." }, a.regle),
      el("div", { class: "details" },
        el("span", { class: `badge ${net ? "net" : ""}`, title: sens }, libelle),
        etat(a.repond ? "répond" : "ne répond pas", a.repond ? "ok" : "alerte"),
        (a.exposition || []).length > 0 && el("span", {}, a.exposition.map((x) => EXPOSITION[x] || x).join(", ")),
        invites && el("span", {}, invites))),
    reglable && el("button", { type: "button", "aria-label": `Régler l'accès de ${a.hote}`, onclick: () => ouvrirReglage(a.hote) }, "Régler l'accès"));
}

function ligneUnite(u) {
  const [libelle, ton] = ETAT[u.etat] || [u.etat, ""];
  return el("li", {},
    el("div", { class: "ligne" }, el("code", {}, u.id), el("span", { class: "badge" }, u.mode)),
    el("div", { class: "details" },
      etat(libelle, ton),
      ilYA(u.depuis, "depuis"),
      u.sante && etat(`santé : ${u.sante}`, u.sante === "ok" ? "ok" : "alerte"),
      u.revision && el("span", {}, "tourne au commit ", el("code", {}, u.revision)),
      u.version && el("code", {}, u.version),
      u.detail && el("span", {}, u.detail)));
}

function directes(liste) {
  if (!liste || liste.length === 0) return null;
  return [
    el("h3", {}, "Adresses directes"),
    el("p", { class: "doux" }, liste.length > 1 ? "Des ports ouverts, joignables sans passer par le proxy :" : "Un port ouvert, joignable sans passer par le proxy :"),
    el("ul", { class: "faits" }, liste.map((d) => el("li", {}, el("code", {}, d.adresse), ", tenu par ", el("code", {}, d.unite)))),
  ];
}

const ecarts = (liste) => liste && liste.length > 0 && el("ul", { class: "ecarts", "aria-label": pluriel(liste.length, "écart") }, liste.map((c) => el("li", { title: c.genre }, el("b", {}, "Écart : "), c.texte)));
const faits = (liste) => liste && liste.length > 0 && el("ul", { class: "faits" }, liste.map((c) => el("li", { title: c.genre }, c.texte)));

function version(clones) {
  if (!clones || clones.length === 0) return el("p", { class: "doux" }, "Pas de clone git.");
  return clones.map((c) => el("p", { class: "doux", title: c.dossier },
    "commit ", el("code", {}, c.commit), c.branche ? ` sur ${c.branche}` : "", c.date ? [" (", ilYA(c.date, "il y a"), ")"] : null,
    c.retard > 0 && ` · ${pluriel(c.retard, "commit")} de retard au dernier fetch`,
    c.modifications > 0 && ` · ${pluriel(c.modifications, "fichier modifié", "fichiers modifiés")} sur place`,
    clones.length > 1 && [" · ", el("code", {}, c.dossier)]));
}

function blocApp(app) {
  const n = (app.ecarts || []).length;
  return el("section", { class: "carte", "aria-label": app.nom },
    el("div", { class: "tete" }, el("h2", {}, app.nom), n > 0 && etat(pluriel(n, "écart"), "alerte")),
    version(app.clones),
    ecarts(app.ecarts),
    (app.adresses || []).length > 0 && [el("h3", {}, "Adresses"), el("ul", { class: "liste" }, app.adresses.map(ligneAdresse))],
    (app.unites || []).length > 0 && [el("h3", {}, "Unités"), el("ul", { class: "liste" }, app.unites.map(ligneUnite))],
    directes(app.directes),
    faits(app.faits));
}

function blocHorsRacine(h) {
  return el("section", { class: "carte" },
    el("ul", { class: "liste" }, ligneUnite(h.unite)),
    (h.adresses || []).length > 0 && [el("h3", {}, "Adresses"), el("ul", { class: "liste" }, h.adresses.map(ligneAdresse))],
    directes(h.directes));
}

// --- La page -----------------------------------------------------------------------------------

function afficher() {
  const racine = $("page");
  const r = page.rapport;
  $("machine").textContent = r ? r.machine : "";
  remplir($("lu"), r && ilYA(r.lu_le, "lu il y a"));
  $("moi").textContent = page.moi || "";
  if (!r) {
    remplir(racine, el("div", { class: "bandeau" }, el("b", {}, page.lookout.etat === "absent" ? "lookout n'est pas là. " : "lookout ne répond pas. "), page.lookout.raison));
    return;
  }
  const apps = r.apps || [];
  const total = (r.ecarts || []).length + apps.reduce((n, a) => n + (a.ecarts || []).length, 0);
  const illisibles = [
    ...Object.entries(r.sources || {}).filter(([, s]) => s.etat === "illisible").map(([nom, s]) => `${nom} : ${s.message || "illisible"}`),
    ...(r.lecteurs || []).filter((l) => l.present && !l.lu).map((l) => `lecteur ${l.mode} : ${l.message || "illisible"}`),
  ];
  remplir(racine, 
    el("div", { class: "resume" },
      el("span", {}, pluriel(apps.length, "app")),
      etat(total === 0 ? "aucun écart" : pluriel(total, "écart"), total === 0 ? "ok" : "alerte"),
      page.portier ? (page.peut_regler ? el("span", { class: "doux" }, "Tu règles les accès d'ici.") : el("span", { class: "doux" }, "Les accès sont réglés par le propriétaire de portier.")) : el("span", { class: "doux" }, "portier n'est pas réglé : les accès ne sont pas montrés."),
      page.portail && el("a", { href: page.portail, target: "_blank", rel: "noopener noreferrer" }, "Le portail")),
    illisibles.length > 0 && el("ul", { class: "ecarts" }, illisibles.map((t) => el("li", {}, el("b", {}, "Illisible : "), t))),
    ecarts(r.ecarts),
    apps.map(blocApp),
    (r.hors_racine || []).length > 0 && [el("p", { class: "partie" }, "Hors des dossiers de production"), el("p", { class: "doux" }, "Ce qui tient une adresse ou un port sans avoir son code sous une racine de production."), r.hors_racine.map(blocHorsRacine)],
    (r.routes_orphelines || []).length > 0 && [el("p", { class: "partie" }, "Routes sans unité"), el("section", { class: "carte" }, el("ul", { class: "liste" }, r.routes_orphelines.map(ligneAdresse)))],
    (r.ports || []).length > 0 && [el("p", { class: "partie" }, "Ports que personne ne réclame"), el("section", { class: "carte" }, el("ul", { class: "liste" }, r.ports.map((p) => el("li", {}, el("code", {}, p.adresse), p.tenu_par ? [", tenu par ", el("code", {}, p.tenu_par)] : null))))],
    el("p", { class: "doux pied" },
      `lookout ${r.version || "?"} · infra ${page.infra} · `,
      (r.lecteurs || []).map((l) => `lecteur ${l.mode} : ${l.present ? (l.lu ? pluriel(l.unites, "unité") : "illisible") : "absent"}`).join(" · ")));
}

async function lire() {
  $("relire").disabled = true;
  try {
    const reponse = await fetch("api/page", { headers: { accept: "application/json" } });
    if (!reponse.ok) throw new Error(`le serveur répond ${reponse.status}`);
    page = await reponse.json();
    afficher();
  } catch (e) {
    $("page").replaceChildren(el("div", { class: "bandeau" }, el("b", {}, "La page n'a pas pu être lue. "), String(e.message || e)));
  } finally {
    $("relire").disabled = false;
  }
}

// --- Le réglage d'une adresse ------------------------------------------------------------------

/** Un ordre à portier, par le serveur d'infra. Rend la réponse, ou lève la phrase du refus. */
async function ordre(chemin, corps) {
  const reponse = await fetch(chemin, { method: "POST", headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify(corps) });
  const v = await reponse.json().catch(() => ({}));
  if (!reponse.ok) throw new Error(v.erreur || `le serveur répond ${reponse.status}`);
  return v;
}

async function ouvrirReglage(hote, message) {
  const boite = $("reglage");
  const fermer = el("button", { type: "button", onclick: () => boite.close() }, "Fermer");
  remplir(boite, el("h2", { id: "reglage-titre" }, hote), el("p", { class: "doux" }, "Lecture des accès…"), el("div", { class: "ligne" }, fermer));
  if (!boite.open) boite.showModal();
  let app;
  try {
    const reponse = await fetch(`api/acces?hote=${encodeURIComponent(hote)}`, { headers: { accept: "application/json" } });
    app = await reponse.json();
    if (!reponse.ok) throw new Error(app.erreur || `le serveur répond ${reponse.status}`);
  } catch (e) {
    remplir(boite, el("h2", { id: "reglage-titre" }, hote), el("p", { class: "message alerte" }, String(e.message || e)), el("h3", {}), fermer);
    return;
  }
  /** Lance un ordre, puis relit le réglage et la page. Un refus s'affiche sans rien fermer. */
  const agir = (chemin, corps) => async (evenement) => {
    if (evenement) evenement.preventDefault();
    try {
      const v = await ordre(chemin, { hote, ...corps });
      await ouvrirReglage(hote, v);
      lire();
    } catch (e) {
      await ouvrirReglage(hote, { erreur: String(e.message || e) });
    }
  };
  const compte = el("input", { type: "email", placeholder: "adresse Google", "aria-label": "Adresse Google à inviter", required: true });
  const note = el("input", { type: "text", maxlength: 80, placeholder: "pour qui ? (note)", "aria-label": "Note de l'invitation" });
  const membres = app.membres || [];
  const invitations = app.invitations || [];
  remplir(boite, 
    el("h2", { id: "reglage-titre" }, hote),
    el("p", { class: "doux" }, app.protegee ? "Protégée : il faut être invité pour y entrer." : "Ouverte à tous : on y entre sans connexion.", app.connue === false && " portier n'a encore vu passer aucune requête pour ce nom."),
    message && message.erreur && el("p", { class: "message alerte", role: "alert" }, message.erreur),
    message && message.message && el("p", { class: "message", role: "status" }, message.message, message.lien && [el("br"), el("code", {}, message.lien)]),
    el("h3", {}, "Qui peut entrer"),
    el("div", { class: "ligne" }, app.protegee
      ? el("button", { type: "button", onclick: agir("api/acces/proteger", { protegee: false }) }, "Ouvrir à tous")
      : el("button", { type: "button", onclick: agir("api/acces/proteger", { protegee: true }) }, "Protéger")),
    el("h3", {}, "Comptes invités"),
    membres.length === 0 ? el("p", { class: "doux" }, "Aucun.") : el("ul", { class: "liste" }, membres.map((m) => el("li", { class: "rang" }, el("span", {}, m.email), el("button", { type: "button", class: "danger", onclick: agir("api/acces/retirer", { email: m.email }) }, "Retirer")))),
    el("form", { class: "ligne", onsubmit: (e) => agir("api/acces/ajouter", { email: compte.value })(e) }, compte, el("button", { type: "submit" }, "Donner l'accès")),
    el("h3", {}, "Invitations en cours"),
    invitations.length === 0 ? el("p", { class: "doux" }, "Aucune.") : el("ul", { class: "liste" }, invitations.map((i) => el("li", { class: "rang" }, el("span", {}, i.note || "(sans note)"), el("button", { type: "button", class: "danger", onclick: agir("api/invitations/retirer", { id: i.id }) }, "Retirer")))),
    el("form", { class: "ligne", onsubmit: (e) => agir("api/invitations", { note: note.value })(e) }, note, el("button", { type: "submit" }, "Créer un lien d'invitation")),
    el("h3", {}),
    fermer);
}

$("relire").addEventListener("click", lire);
lire();
