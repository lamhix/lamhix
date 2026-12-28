# Languages

Lamhix's interface is in English, but what you type can be in other languages: `قفل`
locks the screen, `٥٠ دينار بالدولار` converts currency, and `срщьу` (typed with the
Russian layout still on) finds Chrome. These words live in plain files, one per language,
in [`crates/lamhix-core/languages/`](../crates/lamhix-core/languages). Adding your
language is one file and no Rust.

Every language is on at once, next to English: nobody types another language's words by
accident, so there is nothing to choose in settings.

| File | What it has |
|---|---|
| `ar.toml` | Arabic: words for apps, commands, settings pages, emoji, currencies, cities and the grammar of maths, time and timers, plus the keyboard |
| `ru.toml`, `el.toml` | Russian, Greek: words for all of these, and the keyboard |
| `de.toml`, `es.toml`, `fa.toml`, `fr.toml`, `hi.toml`, `id.toml`, `it.toml`, `ja.toml`, `ko.toml`, `nl.toml`, `pl.toml`, `pt.toml`, `tr.toml`, `uk.toml`, `zh.toml` | German, Spanish, Persian, French, Hindi, Indonesian, Italian, Japanese, Korean, Dutch, Polish, Portuguese, Turkish, Ukrainian, Chinese (both scripts): words for all of these |
| `keyboards.toml` | Only the keyboards of 34 more: Armenian, Assamese, Belarusian, Bengali, Bulgarian, Georgian, Gujarati, Hindi, Kannada, Kazakh, Khmer, Korean, Kurdish, Kyrgyz, Lao, Macedonian, Malayalam, Marathi, Mongolian, Nepali, Odia, Pashto, Persian, Punjabi, Serbian, Sinhala, Tajik, Tamil, Tatar, Telugu, Thai, Ukrainian, Urdu and Uyghur |

Lamhix asks the system which keyboards you have, so among those that share an alphabet it
takes yours. Where a language has several, it knows the usual one. Chinese and Japanese are
written through an input method, not one letter for each key, so there is none for them.

## Trying words without building Lamhix

Put a file in the `languages` folder beside your `settings.toml`
(`%APPDATA%\lamhix\languages`, `~/Library/Application Support/lamhix/languages`,
`~/.config/lamhix/languages`) and restart Lamhix. It works like a built-in one, so you
can try a whole language this way, or keep a few words of your own. A file with a
mistake is left out and the mistake is written to Lamhix's log.

## The file

Every section is optional except `name`. Write words the way people spell them: Lamhix
compares them without case and accents, and for Arabic without hamza on alef, taa marbuta,
alef maqsura or short vowels. Use `ar.toml` as the example of every section.

```toml
name = "Spanish"

# Words for apps, under the English word their names contain.
[apps]
calculator = ["calculadora"]
settings = ["configuración", "ajustes"]

# Lamhix's commands, by id. The ids are in crates/lamhix-core/src/commands.rs.
[commands]
"cmd:lock" = ["bloquear", "bloquear pantalla"]
"cmd:restart" = ["reiniciar"]
"layout:left" = ["mitad izquierda"]

# Pages of the system's settings, by their English title in Lamhix.
[settings]
"Bluetooth" = ["bluetooth"]
"Sound" = ["sonido"]

# Emoji, under English words of their names: ":corazón" finds the hearts.
[emoji]
heart = ["corazón"]
fire = ["fuego"]

# Currency names, by ISO code.
[currencies]
EUR = ["euro", "euros"]
MXN = ["peso", "pesos"]

# City names, by time zone (the IANA name).
[cities]
"Europe/Madrid" = ["madrid"]

# Names of languages, by code: "traducir hola a francés".
[languages]
fr = ["francés"]

# Words of what you type, next to the English ones.
[words]
to = ["a", "en"]                    # "5 km a mi", "100 usd en eur"
to_prefix = []                      # glued to a currency, as Arabic "بال"
now = ["ahora", "hora", "fecha"]
time_in = ["hora en"]               # "hora en tokio"
timer = ["temporizador"]            # "temporizador 10 min"
seconds = ["segundos"]
minutes = ["minutos"]
hours = ["horas"]
clipboard = ["portapapeles"]        # then a space: clipboard history
image = ["imagen", "imágenes"]      # after it: only images ("portapapeles imágenes")
file = ["archivo", "archivos"]      # after it: only files
folder = ["carpeta"]                # then a space: search folders ("carpeta fotos")
workspace = ["espacio"]             # "espacio trabajo": save or open a workspace
translate = ["traducir"]            # "traducir hola"
password = ["contraseña"]
# Scheduled tasks: "cada lunes a las 9:00 correo", "recuérdame en 20 minutos llamar"
every = ["cada", "todos los"]
daily = ["diariamente"]              # "every day" in one word
at = ["a las"]
after = ["en"]                      # "en 20 minutos"
today = ["hoy"]
tomorrow = ["mañana"]
day = ["día"]
weekday = ["día laborable"]
month = ["mes"]
monthly = ["mensualmente"]          # "every month" in one word
day_of_month = ["el", "el día"]     # "cada mes el 5"
and = ["y"]
remind = ["recuérdame"]
monday = ["lunes"]                  # and the other six

# For a script that isn't Latin: what each key types, as the US QWERTY key in the
# same place, so a search typed with your layout still on finds what the keys spelled,
# and Fix Wrong Keyboard Layout works both ways. Capitals of your letters are worked out;
# write a capital or a shifted symbol only for other things Shift types.
[keyboard]
"й" = "q"
"ц" = "w"
"№" = "#"
```

A word in the letters of English finds something once it is typed in full, or from its
fourth letter, so that it stays out of the way of the apps you look for.

## Checking it

`cargo test -p lamhix-core` checks every built-in file: that it reads, and that each
command id, settings page, time zone, currency code and emoji word names
something real (a typo would otherwise quietly do nothing). Then open Lamhix and type a
few of your words.

To send it, add the file to `crates/lamhix-core/languages/`, list it in `BUILT_IN` at
the top of `crates/lamhix-core/src/lang.rs`, and add a row to the table above.
