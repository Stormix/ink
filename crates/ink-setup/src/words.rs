//! Setup's text in English and French. The English is the key.

use std::{
    fmt::Display,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

static IN_FRENCH: AtomicBool = AtomicBool::new(false);

/// Follows the language Windows is in.
pub fn choose() {
    let french = rune::system_languages()
        .first()
        .is_some_and(|tag| tag.to_lowercase().starts_with("fr"));
    #[cfg(debug_assertions)]
    let french = french || std::env::var_os("INK_SETUP_FRENCH").is_some();
    IN_FRENCH.store(french, Relaxed);
}

pub fn t(text: &'static str) -> &'static str {
    if !IN_FRENCH.load(Relaxed) {
        return text;
    }
    FRENCH
        .iter()
        .find(|(english, _)| *english == text)
        .map_or(text, |(_, french)| french)
}

/// `t` with `{0}`, `{1}` and so on filled in.
pub fn tf(text: &'static str, values: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut rest = t(text);
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let (slot, after) = after.split_once('}').expect("every slot closes");
        let slot: usize = slot.parse().expect("slots are numbers");
        out.push_str(&values[slot].to_string());
        rest = after;
    }
    out + rest
}

const FRENCH: &[(&str, &str)] = &[
    ("Ink design", "Design Ink"),
    ("Install Ink", "Installer Ink"),
    ("Update Ink", "Mettre à jour Ink"),
    ("Reinstall Ink", "Réinstaller Ink"),
    (
        "A native design editor for you and your local agents.",
        "Un éditeur de design natif pour vous et vos agents locaux.",
    ),
    (
        "Version {0}. Installs for your account only, so Windows won’t ask for an administrator.",
        "Version {0}. S’installe uniquement pour votre compte, donc Windows ne demandera pas d’administrateur.",
    ),
    (
        "Version {0} replaces {1}. Your designs, drafts and settings stay.",
        "La version {0} remplace la {1}. Vos designs, brouillons et réglages sont conservés.",
    ),
    (
        "Puts back the files of version {0}. Your designs, drafts and settings stay.",
        "Rétablit les fichiers de la version {0}. Vos designs, brouillons et réglages sont conservés.",
    ),
    ("Options", "Options"),
    ("Install", "Installer"),
    ("Update", "Mettre à jour"),
    ("Reinstall", "Réinstaller"),
    (
        "The defaults suit most people.",
        "Les choix par défaut suffisent en général.",
    ),
    ("Install location", "Emplacement"),
    ("Browse…", "Parcourir…"),
    ("Choose where to install Ink", "Choisir où installer Ink"),
    (
        "To move Ink, remove it first.",
        "Pour déplacer Ink, désinstallez-le d’abord.",
    ),
    (
        "Open .ink files with Ink",
        "Ouvrir les fichiers .ink avec Ink",
    ),
    (
        "Add a desktop shortcut",
        "Ajouter un raccourci sur le bureau",
    ),
    ("Add ink-cli to PATH", "Ajouter ink-cli au PATH"),
    (
        "For scripts and exports from a terminal.",
        "Pour les scripts et les exports depuis un terminal.",
    ),
    ("Back", "Retour"),
    ("Installing", "Installation"),
    ("Installing Ink", "Installation d’Ink"),
    ("Removing", "Désinstallation"),
    ("Checking the files", "Vérification des fichiers"),
    ("Copying {0}", "Copie de {0}"),
    ("Putting everything back", "Remise en l’état"),
    ("Cancel", "Annuler"),
    ("Close", "Fermer"),
    ("Ink is ready", "Ink est prêt"),
    (
        "It’s in your Start menu.",
        "Il est dans votre menu Démarrer.",
    ),
    (
        "Next is a short setup for your language, colours and agent. You can skip it.",
        "Il reste à choisir votre langue, vos couleurs et votre agent. Vous pouvez passer cette étape.",
    ),
    ("Open Ink", "Ouvrir Ink"),
    ("Ink is still open", "Ink est encore ouvert"),
    (
        "Save your work and close Ink, then try again. Agents connected to it will disconnect.",
        "Enregistrez votre travail et fermez Ink, puis réessayez. Les agents connectés seront déconnectés.",
    ),
    ("An agent is connected", "Un agent est connecté"),
    (
        "Close the app your agent runs in, or end its session, then try again.",
        "Fermez l’application de votre agent, ou terminez sa session, puis réessayez.",
    ),
    (
        "Has unsaved changes",
        "Contient des modifications non enregistrées",
    ),
    ("Started by {0}", "Lancé par {0}"),
    ("Is running", "En cours d’exécution"),
    ("and {0} more", "et {0} de plus"),
    ("Try again", "Réessayer"),
    ("Remove Ink?", "Désinstaller Ink ?"),
    (
        "Designs you saved to files stay where they are.",
        "Les designs que vous avez enregistrés dans des fichiers restent où ils sont.",
    ),
    (
        "Keep drafts, recovered work and settings",
        "Garder les brouillons, le travail récupéré et les réglages",
    ),
    (
        "Drafts live inside Ink. Without this, they are deleted for good.",
        "Les brouillons sont stockés dans Ink. Sans cette option, ils sont supprimés définitivement.",
    ),
    ("Remove Ink", "Désinstaller Ink"),
    ("Ink is removed", "Ink est désinstallé"),
    (
        "Your drafts and settings are still here if you install it again.",
        "Vos brouillons et réglages seront toujours là si vous le réinstallez.",
    ),
    ("Ink wasn’t installed", "Ink n’a pas été installé"),
    ("Ink wasn’t removed", "Ink n’a pas été désinstallé"),
    ("Ink isn’t installed", "Ink n’est pas installé"),
    (
        "Ink isn’t installed for this account.",
        "Ink n’est pas installé pour ce compte.",
    ),
    (
        "Setup is already running.",
        "Le programme d’installation est déjà ouvert.",
    ),
    ("Setup was cancelled.", "L’installation a été annulée."),
    (
        "Setup stopped after an internal error.",
        "L’installation s’est arrêtée après une erreur interne.",
    ),
    (
        "Ink is already installed in {0}. Remove it first to move it.",
        "Ink est déjà installé dans {0}. Désinstallez-le d’abord pour le déplacer.",
    ),
    (
        "This copy of setup is incomplete or damaged. Download it again.",
        "Ce programme d’installation est incomplet ou endommagé. Téléchargez-le à nouveau.",
    ),
    (
        "Ink can’t be installed in this folder. Choose another one.",
        "Ink ne peut pas être installé dans ce dossier. Choisissez-en un autre.",
    ),
    (
        "Choose a folder without ; or % in its path.",
        "Choisissez un dossier dont le chemin ne contient ni ; ni %.",
    ),
    (
        "This folder has other files in it. Choose an empty one.",
        "Ce dossier n’est pas vide. Choisissez-en un autre.",
    ),
    (
        "{0} isn’t the file setup installed. Move it elsewhere, then try again.",
        "{0} n’est pas le fichier installé à l’origine. Déplacez-le, puis réessayez.",
    ),
    (
        "Another program is using {0}. Close it, then try again.",
        "Un autre programme utilise {0}. Fermez-le, puis réessayez.",
    ),
    (
        "Setup couldn’t put everything back. Start setup again to finish.",
        "Tout n’a pas pu être remis en l’état. Relancez l’installation pour terminer.",
    ),
    (
        "Setup’s record of this installation is missing or damaged, so nothing was removed.",
        "La liste des fichiers installés est absente ou endommagée, donc rien n’a été supprimé.",
    ),
    (
        "Some drafts or settings are still there.",
        "Il reste des brouillons ou des réglages.",
    ),
    (
        "Windows didn’t accept Ink’s settings.",
        "Windows a refusé les réglages d’Ink.",
    ),
    (
        "Your PATH has an unusual format, so setup won’t change it.",
        "Votre PATH a un format inhabituel, donc il ne sera pas modifié.",
    ),
    (
        "Windows didn’t say which programs are running, so setup can’t tell if Ink is open.",
        "Windows n’a pas indiqué les programmes en cours, donc impossible de savoir si Ink est ouvert.",
    ),
    (
        "The disk is full. Free some space, then try again.",
        "Le disque est plein. Libérez de l’espace, puis réessayez.",
    ),
    (
        "Windows refused access to {0}.",
        "Windows a refusé l’accès à {0}.",
    ),
    ("Setup couldn’t use {0}.", "Impossible d’utiliser {0}."),
    (
        "{0} appeared while setup was running.",
        "{0} est apparu pendant l’installation.",
    ),
    (
        "{0} is damaged, so setup left the files as they are.",
        "{0} est endommagé, donc les fichiers ont été laissés tels quels.",
    ),
];
