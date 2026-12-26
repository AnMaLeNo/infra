// La page d'infra : ce que lookout lit de la machine, et le chemin vers portier, où se règlent les accès.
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
  const reglage = (a.acces === "protegee" || a.acces === "ouverte") && page.reglages && page.reglages[a.hote];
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
    reglage && el("a", { class: "bouton", href: reglage, target: "_blank", rel: "noopener noreferrer", "aria-label": `Régler l'accès de ${a.hote} dans portier (nouvel onglet)` }, "Régler l'accès"));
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

/** Où se règlent les accès, dit à la personne qui regarde. */
function phraseAcces() {
  if (!page.portier) return "portier n'est pas réglé ou ne répond pas : les accès ne se règlent pas d'ici.";
  if (!page.proprietaire) return "Les accès sont réglés par le propriétaire de portier.";
  return page.reglages ? "Les accès se règlent dans portier." : "portier n'a pas dit où régler chaque accès : passe par le portail.";
}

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
      el("span", { class: "doux" }, phraseAcces()),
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

$("relire").addEventListener("click", lire);
lire();
