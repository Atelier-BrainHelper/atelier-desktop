#!/usr/bin/env python3
"""Builds the search keywords of the icon picker (assets/search/*.tsv).

Usage: scripts/generate_icon_keywords.py DOWNLOADS_FOLDER

The folder holds these files, downloaded once:
  emojibase-en.json  https://cdn.jsdelivr.net/npm/emojibase-data@16.0.3/en/data.json
  emojibase-fr.json  https://cdn.jsdelivr.net/npm/emojibase-data@16.0.3/fr/data.json
  ionicons-data.json https://raw.githubusercontent.com/ionic-team/ionicons/v8.1.1/src/data.json

Each output line is: icon, TAB, its name words, TAB, its other keywords.
Words are lowercase, without accents, as the app compares them. The two
tables below add what the sources lack: ideas people search for (a penguin
for "ice"), and French words for the symbols.
"""

import json
import pathlib
import re
import sys
import unicodedata

VARIATION_SELECTOR = "️"

EXTRA_EMOJI_KEYWORDS = {
    "🐧": "ice snow cold winter polar glace neige froid hiver",
    "🐻‍❄": "ice snow cold winter arctic glace neige froid hiver",
    "🦭": "ice cold polar sea glace froid mer",
    "⛄": "ice cold winter froid hiver bonhomme",
    "☃": "ice cold winter froid hiver bonhomme",
    "❄": "ice cold winter glace froid hiver",
    "🧊": "cold frozen froid gele",
    "🥶": "ice freezing winter glace gele hiver",
    "🐬": "sea ocean water mer ocean eau",
    "🐳": "sea ocean water mer ocean eau",
    "🐋": "sea ocean water mer ocean eau",
    "🦈": "sea ocean water mer ocean eau",
    "🐙": "sea ocean water mer ocean eau",
    "🚀": "launch startup space fusee lancement espace",
    "💡": "idea tip light idee astuce lumiere",
    "📝": "note write notes ecrire",
    "📚": "library study read bibliotheque etudes lire",
    "💼": "work job business travail boulot",
    "💰": "money finance budget argent",
    "💸": "money spending budget argent depenses",
    "🏠": "home house maison",
    "✈": "travel trip flight voyage vol",
    "🌍": "world earth travel monde terre voyage",
    "🎯": "goal target focus objectif cible",
    "🔥": "hot important urgent chaud",
    "⭐": "favorite important favori",
    "❤": "love favorite amour favori",
    "🎮": "game gaming jeu jeux",
    "🎵": "music song musique chanson",
    "🍳": "cooking recipe cuisine recette",
    "💪": "gym sport fitness muscle",
    "🧠": "brain think knowledge cerveau reflechir savoir",
    "🐛": "bug insect error insecte erreur",
    "✅": "done task todo fait tache",
    "📅": "calendar date agenda calendrier",
}

EXTRA_SYMBOL_KEYWORDS = {
    "document": "file page note fichier", "folder": "directory dossier",
    "book": "read library livre lire", "bookmark": "save marque page",
    "star": "favorite etoile favori", "heart": "love coeur amour favori",
    "flag": "goal drapeau objectif", "sparkles": "magic new ai etincelles magie nouveau",
    "flame": "fire hot feu flamme chaud", "flash": "lightning bolt fast eclair rapide",
    "rocket": "launch space startup fusee", "planet": "space saturn planete espace",
    "globe": "world web earth monde terre", "map": "travel carte voyage",
    "location": "pin place lieu adresse", "navigate": "direction compass boussole",
    "airplane": "flight travel trip avion vol voyage", "briefcase": "work job business travail mallette",
    "school": "education study ecole etudes", "people": "team group users equipe groupe gens",
    "mail": "email letter courrier lettre", "chatbubbles": "chat message conversation discussion",
    "call": "phone telephone appel", "megaphone": "marketing announce annonce",
    "notifications": "bell alert reminder cloche rappel", "time": "clock schedule horloge heure temps",
    "checkbox": "task todo done tache fait", "stats-chart": "graph data analytics statistiques graphique",
    "layers": "stack couches pile", "grid": "table layout grille tableau",
    "shapes": "design formes", "square": "shape carre forme", "triangle": "shape forme",
    "ellipse": "circle round cercle rond", "copy": "duplicate squares copie", "file-tray": "inbox archive boite",
    "code": "dev programming developpement", "terminal": "console shell command commande",
    "bug": "insect error insecte erreur", "build": "tools settings outils reglages",
    "construct": "tools hammer work outils marteau chantier", "extension-puzzle": "plugin addon extension",
    "flask": "science lab experiment laboratoire", "nuclear": "radiation atom nucleaire atome",
    "key": "password access cle mot passe", "lock-closed": "secure private security cadenas prive securite",
    "eye": "view watch oeil voir", "image": "photo picture", "videocam": "video camera film",
    "musical-notes": "music song musique chanson", "volume-high": "sound audio son",
    "color-palette": "art design paint couleur peinture", "brush": "paint art pinceau peinture",
    "game-controller": "gaming play manette jeu", "american-football": "sport ball ballon",
    "baseball": "sport ball balle", "barbell": "gym fitness weight muscu poids sport",
    "basket": "shopping groceries panier courses", "shirt": "clothes fashion vetement chemise",
    "gift": "present birthday cadeau anniversaire", "ticket": "event billet evenement",
    "card": "credit payment carte paiement", "cash": "money coins argent billets",
    "wallet": "money finance budget portefeuille argent", "cafe": "coffee tea cup tasse the",
    "restaurant": "food cutlery fourchette manger", "fast-food": "burger food manger",
    "pizza": "food manger", "ice-cream": "dessert glace", "egg": "breakfast oeuf",
    "fish": "sea animal poisson mer", "paw": "pet animal dog cat patte chien chat",
    "leaf": "nature plant ecology feuille plante", "water": "drop rain eau goutte pluie",
    "cloud": "weather sync nuage meteo", "sunny": "sun weather summer soleil meteo ete",
    "moon": "night dark lune nuit", "bed": "sleep hotel lit dormir", "skull": "death danger crane mort",
    "warning": "alert danger attention alerte", "trash": "delete bin poubelle supprimer",
}


def words_of(text):
    """The comparable words of a text."""
    decomposed = unicodedata.normalize("NFD", text)
    plain = "".join(c for c in decomposed if not unicodedata.combining(c)).lower()
    return [word for word in re.split(r"[^\w]+", plain) if word and word != "_"]


def unique(words, excluded=()):
    """The words once each, in order, without the excluded ones."""
    return list(dict.fromkeys(word for word in words if word not in excluded))


def tsv_line(icon, name_words, keywords):
    names = unique(name_words)
    return f"{icon}\t{' '.join(names)}\t{' '.join(unique(keywords, names))}\n"


def main(downloads, output):
    english = json.loads((downloads / "emojibase-en.json").read_text())
    french = {e["hexcode"]: e for e in json.loads((downloads / "emojibase-fr.json").read_text())}
    lines = []
    for entry in english:
        key = entry["emoji"].replace(VARIATION_SELECTOR, "")
        other = french.get(entry["hexcode"], {})
        names = words_of(entry["label"]) + words_of(other.get("label", ""))
        keywords = []
        for tag in entry.get("tags", []) + other.get("tags", []):
            keywords += words_of(tag)
        keywords += EXTRA_EMOJI_KEYWORDS.get(key, "").split()
        lines.append(tsv_line(key, names, keywords))
    (output / "emoji-keywords.tsv").write_text("".join(lines))

    ionicons = {i["name"]: i for i in json.loads((downloads / "ionicons-data.json").read_text())["icons"]}
    catalog = (pathlib.Path(__file__).parent.parent / "src/page_icons.rs").read_text()
    block = catalog.split("page_symbols!(\n", 1)[1].split(");", 1)[0]
    symbols = re.findall(r'"([a-z0-9-]+)"', block)
    symbol_lines = []
    for name in symbols:
        keywords = []
        for tag in ionicons[name].get("tags", []):
            keywords += words_of(tag)
        keywords += EXTRA_SYMBOL_KEYWORDS.get(name, "").split()
        symbol_lines.append(tsv_line(name, words_of(name), keywords))
    (output / "symbol-keywords.tsv").write_text("".join(symbol_lines))
    print(len(lines), "emoji,", len(symbol_lines), "symbols")


if __name__ == "__main__":
    main(pathlib.Path(sys.argv[1]), pathlib.Path(__file__).parent.parent / "assets/search")
