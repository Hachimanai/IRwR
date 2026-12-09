"""Banc d'écran : `ide/ui/` servi en statique à un navigateur de Playwright, avec un bouchon de
`window.__TAURI__` nourri par les sorties de référence de `tests/fixtures/contrat/`."""

import functools
import mimetypes
import re
import threading
import urllib.parse
from collections.abc import Iterator
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

import pytest
from banc import CONFIGURATION, SORTIE, UI, Ecran
from playwright.sync_api import Browser, Error, Route, sync_playwright

# Navigateurs essayés dans l'ordre, par un vrai lancement ; le premier qui démarre sert.
NAVIGATEURS = ("webkit", "chromium")
DELAI_DE_LANCEMENT = 15_000  # ms
LONGUEUR_D_UNE_RAISON = 320  # caractères
COMMANDE_D_INSTALLATION = "uv run playwright install chromium"
# Origine des fichiers de out/ que rend le `convertFileSrc` du bouchon.
ASSET = "http://asset.localhost/"

# Clé du navigateur qui a tourné et des raisons des autres, pour le résumé de pytest.
VU = pytest.StashKey[tuple[str | None, dict[str, str]]]()


class _Servi(SimpleHTTPRequestHandler):
    """Fichiers de `ide/ui/` avec la CSP de `tauri.conf.json`, comme dans la fenêtre réelle."""

    def end_headers(self) -> None:
        self.send_header("Content-Security-Policy", CONFIGURATION["app"]["security"]["csp"])
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, format: str, *args: Any) -> None:
        pass


@pytest.fixture(scope="session")
def serveur() -> Iterator[str]:
    """Origine du serveur statique, sur la boucle locale seulement."""
    servi = ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(_Servi, directory=str(UI)))
    fil = threading.Thread(target=servi.serve_forever, daemon=True)
    fil.start()
    yield f"http://127.0.0.1:{servi.server_address[1]}"
    servi.shutdown()
    servi.server_close()


def _raison(erreur: Error) -> str:
    """Le message de lancement de Playwright sur une ligne, sans son cadre."""
    texte = re.sub(r"[╔╗╚╝║═]", " ", erreur.message)
    return re.sub(r"\s+", " ", texte).strip()[:LONGUEUR_D_UNE_RAISON]


def pytest_collection_modifyitems(items: list[pytest.Item]) -> None:
    """Le banc passe en dernier : son navigateur, ouvert pour la session, garde une boucle asyncio
    qui ferait échouer l'`asyncio.run` des autres tests."""
    ici = Path(__file__).parent
    items.sort(key=lambda item: ici in item.path.parents)


@pytest.fixture(scope="session")
def navigateur(request: pytest.FixtureRequest) -> Iterator[Browser]:
    """Le premier de `NAVIGATEURS` qui démarre ; sauté, avec les raisons, si aucun ne démarre."""
    raisons: dict[str, str] = {}
    with sync_playwright() as playwright:
        for nom in NAVIGATEURS:
            try:
                lance = getattr(playwright, nom).launch(timeout=DELAI_DE_LANCEMENT)
            except Error as erreur:
                raisons[nom] = _raison(erreur)
                continue
            request.config.stash[VU] = (nom, raisons)
            yield lance
            lance.close()
            return
        request.config.stash[VU] = (None, raisons)
        pytest.skip(f"aucun navigateur ne démarre ({COMMANDE_D_INSTALLATION}) : {raisons}")


@pytest.fixture
def ecran(navigateur: Browser, serveur: str) -> Iterator[Ecran]:
    """Une page neuve ; une requête hors du serveur local est arrêtée et relevée. Elle fait échouer
    le test à son démontage, comme une erreur de la page."""
    contexte = navigateur.new_context()
    page = contexte.new_page()
    vu = Ecran(page, serveur)

    def filtrer(route: Route) -> None:
        url = route.request.url
        if url.startswith(f"{serveur}/"):
            route.continue_()
        elif url.startswith(ASSET):
            # Le protocole asset de la fenêtre réelle : un fichier de `vu.sortie`, sinon 404.
            chemin = urllib.parse.unquote(urllib.parse.urlsplit(url).path[1:])
            relatif = chemin.removeprefix(f"{SORTIE}/")
            corps = vu.lire(relatif) if relatif != chemin else None
            route.fulfill(
                status=200 if corps is not None else 404,
                body=corps or b"",
                content_type=mimetypes.guess_type(relatif)[0] or "text/plain",
                headers={"Access-Control-Allow-Origin": "*"},
            )
        else:
            vu.distantes.append(route.request.url)
            route.abort()

    page.route("**/*", filtrer)
    page.on("pageerror", lambda erreur: vu.erreurs.append(str(erreur)))
    page.on(
        "console",
        lambda message: vu.erreurs.append(message.text) if message.type == "error" else None,
    )
    yield vu
    contexte.close()
    vu.relever()


def pytest_terminal_summary(terminalreporter: Any, config: pytest.Config) -> None:
    """Dit quel navigateur a fait tourner le banc, et pourquoi les autres ont été écartés."""
    if VU not in config.stash:
        return
    nom, raisons = config.stash[VU]
    terminalreporter.write_sep("-", "banc d'écran")
    terminalreporter.write_line(f"navigateur : {nom or 'aucun, banc sauté'}")
    for ecarte, raison in raisons.items():
        terminalreporter.write_line(f"{ecarte} écarté : {raison}")
