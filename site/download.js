/* Mindy website: EN/ES switch, OS-aware direct downloads, phone share link, optional latest-release links.
   No libraries. The only network call is the GitHub API, and only if it succeeds the links are swapped.
   English is the HTML source; the Spanish dictionary below is applied on top of it. */
(function () {
  'use strict';

  var STORE_KEY = 'mindy-lang';
  var API = 'https://api.github.com/repos/xmasdv/mindy/releases/latest';
  var ORIGIN = 'https://github.com/xmasdv/mindy/releases/download/';
  var SITE_URL = 'https://mindy.email/';
  var SUFFIX = { win: '_x64-setup.exe', mac: '_universal.dmg', appimage: '_amd64.AppImage', deb: '_amd64.deb' };

  var ES = {
    'meta.title': `Mindy: todas tus cuentas de correo en una sola ventana`,
    'meta.desc': `Mindy es una app de correo gratuita y de código abierto para tu computadora. Gmail, Outlook, iCloud, Yahoo y tu correo de trabajo en una sola ventana, sin anuncios.`,
    'skip': `Ir al contenido`,
    'nav.label': `Secciones de la página`,
    'nav.works': `Tu correo`,
    'nav.privacy': `Privacidad`,
    'nav.faq': `Preguntas`,
    'nav.download': `Descargar`,
    'lang.label': `Idioma`,
    'hero.h1': `Todos tus correos. Una sola app.`,
    'hero.lede': `Gmail, Outlook, iCloud, Yahoo y el correo de tu negocio, juntos en tu computadora. Gratis y sin anuncios.`,
    'dl.win': `Descargar gratis para Windows`,
    'dl.mac': `Descargar gratis para Mac`,
    'dl.linux': `Descargar gratis para Linux`,
    'reassure': `Tus correos siguen en tu cuenta de siempre. Si lo desinstalas, no pierdes nada.`,
    'dl.version': `Versión`,
    'dl.others': `Otros sistemas:`,
    'cap.hero': `Datos de ejemplo.`,
    'alt.hero': `La ventana principal de Mindy: la barra lateral muestra Todas las bandejas y dos cuentas, la lista de mensajes muestra correos de ambas, y el lector de la derecha muestra un mensaje abierto con sus imágenes bloqueadas.`,
    'phone.note': `Mindy es para tu computadora (Windows, Mac y Linux). Todavía no hay app para celular.`,
    'share.btn': `Compartir el link`,
    'share.ok': `Link copiado`,
    'share.fail': `Copia esta dirección:`,
    'works.h2': `Funciona con el correo que ya usas`,
    'works.lede': `Cuentas personales y de trabajo, lado a lado.`,
    'prov.work': `Microsoft 365 para el trabajo`,
    'prov.domain': `El correo de tu propio dominio o hosting`,
    'every.h2': `Todo en un solo lugar`,
    'every.lede': `Todas tus bandejas juntas. Busca en todas tus cuentas a la vez y recibe un aviso cuando llegue correo nuevo.`,
    'alt.search': `Mindy buscando en todas las cuentas a la vez: 14 resultados para «planning» de todas las cuentas en una sola lista.`,
    'priv.h2': `Tus correos, seguros en tu servidor. Siempre.`,
    'priv.1': `<strong>Sin intermediarios.</strong> Mindy conecta tu computadora directo con tu proveedor, sin servidores en el medio. A diferencia de Outlook o Thunderbird, no descarga copias de tus mensajes ni adjuntos en tu disco: solo los muestra mientras los lees.`,
    'priv.2': `<strong>Sin anuncios.</strong> Es gratis, sin publicidad y de código abierto para que todo el mundo pueda ver cómo funciona.`,
    'priv.3': `<strong>Sin rastreo.</strong> No recolectamos ni analizamos tu actividad. Las imágenes quedan bloqueadas hasta que tú las permitas, y los rastreadores detectados se bloquean siempre.`,
    'priv.link': `Lee la política de privacidad`,
    'mist.h2': `Te protege de los errores`,
    'mist.1': `<strong>Deshacer envío.</strong> Cancela un correo durante 5 segundos después de pulsar Enviar.`,
    'mist.2': `<strong>Deshacer un movimiento o una eliminación.</strong> Pulsa {undo} para recuperarlo.`,
    'mist.3': `<strong>Avisos.</strong> Mindy te avisa de remitentes falsos y enlaces sospechosos.`,
    'alt.reply': `La caja de respuesta de Mindy abierta debajo del mensaje que lees, encima del mensaje original.`,
    'faq.h2': `Preguntas`,
    'q.free': `¿Es gratis? ¿Por qué?`,
    'a.free': `Sí, y lo va a seguir siendo. Mindy es un proyecto de código abierto, hecho para aportar a la comunidad open source. Sin anuncios, y no vive de tus datos.`,
    'q.email': `¿Funciona con mi correo?`,
    'a.email': `Sí: Gmail, Outlook y Hotmail, Microsoft 365 para el trabajo, iCloud, Yahoo y cualquier correo de tu propio dominio o hosting.`,
    'q.uninstall': `¿Pierdo algo si lo desinstalo?`,
    'a.uninstall': `No. Tu correo sigue en tu cuenta. Mindy solo lo muestra.`,
    'q.offline': `¿Funciona sin internet?`,
    'a.offline': `Necesita conexión para leer el correo. Las listas aparecen al instante y luego se actualizan.`,
    'q.phone': `¿Hay app para celular?`,
    'a.phone': `Todavía no. Mindy funciona en Windows, Mac y Linux.`,
    'q.calendar': `¿Tiene calendario?`,
    'a.calendar': `Todavía no, llega muy pronto.`,
    'q.safe': `¿Es realmente seguro?`,
    'a.safe': `El <a href="https://github.com/xmasdv/mindy">código es público en GitHub</a>, así que cualquiera puede revisarlo. Las contraseñas se guardan en el almacén seguro de tu computadora, y tu correo va directo entre tu computadora y tu proveedor, nunca pasa por Mindy.`,
    'oss.line': `Gratis y de código abierto · <a href="https://github.com/xmasdv/mindy">Ver el código en GitHub</a>`,
    'dl.all': `Todas las descargas`,
    'cta.all': `Todas las descargas`,
    'cta.h2': `Listo cuando tú lo estés.`,
    'cta.lede': `Descarga gratis. Funciona en Windows, Mac y Linux.`,
    'foot.label': `Pie de página`,
    'foot.text': `Mindy · gratis y de código abierto`,
    'foot.help': `Ayuda: soporte@mindy.email`,
    'foot.privacy': `Política de privacidad`,
    'foot.source': `Código fuente`,
    'dlp.title': `Descargar Mindy`,
    'dlp.desc': `Descarga Mindy para Windows, Mac o Linux. Gratis y de código abierto.`,
    'dlp.h1': `Descargar Mindy`,
    'dlp.lede': `Gratis y de código abierto. Versión <span data-version-text>1.6.0</span>.`,
    'dlp.cards': `Descargas`,
    'dlp.yours': `Tu sistema`,
    'card.win.req': `Windows 10 u 11, de 64 bits.`,
    'card.win.file': `Instalador (.exe)`,
    'card.win.btn': `Descargar para Windows`,
    'card.win.note': `El instalador agrega Microsoft WebView2 si tu PC no lo tiene, algo común en Windows 10.`,
    'card.mac.req': `Macs con Apple Silicon e Intel: una sola descarga para ambas.`,
    'card.mac.file': `Imagen de disco (.dmg)`,
    'card.mac.btn': `Descargar para Mac`,
    'card.mac.note': `Abre el archivo y arrastra Mindy a Aplicaciones.`,
    'card.lin.req': `PCs de 64 bits (x86_64).`,
    'card.lin.appimage': `AppImage (cualquier distribución)`,
    'card.lin.deb': `.deb (Ubuntu, Debian)`,
    'card.lin.note': `Necesita WebKitGTK 4.1 y un servicio de llavero como GNOME Keyring o KWallet. El AppImage también necesita FUSE 2 (libfuse2).`,
    'whats.h2': `Novedades de la versión 1.6`,
    'whats.1': `Haz clic en una dirección de correo en una página web y Mindy abre un mensaje nuevo. Los correos guardados en tu computadora también se abren en Mindy.`,
    'whats.2': `{undo} deshace tu último movimiento, archivado, envío a correo no deseado o eliminación en esta sesión.`,
    'whats.3': `Mira quién te escribió de verdad: una verificación de remitentes confirmados y una advertencia para nombres falsos.`,
    'whats.4': `Las cuentas de trabajo y escuela de Microsoft 365 se pueden agregar junto a tus cuentas personales de Outlook.com y Hotmail.`,
    'whats.all': `Todos los cambios`,
    'os.h2': `Código abierto`,
    'os.text': `El código de Mindy es público. Cualquiera puede leerlo, revisarlo y mejorarlo.`,
    'os.btn': `Ver el código en GitHub`,
    'os.versions': `Todas las versiones`,
    'pp.title': `Mindy — Política de privacidad`,
    'pp.nav.home': `Inicio`,
    'pp.nav.download': `Descargar`,
    'pp.h1': `Política de privacidad`,
    'pp.eff': `Cliente de correo de escritorio Mindy. Fecha de entrada en vigor: 18 de diciembre de 2026.`,
    'pp.sum.h2': `Resumen`,
    'pp.sum.1': `Mindy es una aplicación de escritorio que se ejecuta en tu computadora. Se conecta <strong>directamente</strong> a tu proveedor de correo. No hay servidor de Mindy.`,
    'pp.sum.2': `Los desarrolladores de Mindy <strong>no recopilan, reciben, almacenan, venden ni comparten</strong> ninguno de tus datos: ni tu correo, contactos, credenciales, uso o información del dispositivo.`,
    'pp.sum.3': `No hay telemetría, ni analítica, ni publicidad.`,
    'pp.sum.4': `Mindy es de código abierto (licencia MIT), así que cada afirmación de esta página se puede comprobar en el <a href="https://github.com/xmasdv/mindy">código fuente</a>.`,
    'pp.data.h2': `Qué datos maneja Mindy y dónde se quedan`,
    'pp.data.lead': `Todo el procesamiento ocurre en tu computadora. Mindy maneja los siguientes datos solo para ofrecerte sus funciones de correo:`,
    'pp.th.data': `Datos`,
    'pp.th.where': `Dónde se guardan`,
    'pp.r1.a': `Cuerpos de los mensajes, adjuntos, listas de carpetas, resultados de búsqueda`,
    'pp.r1.b': `Solo en memoria, mientras la app está abierta. Nunca se escriben en disco salvo que tú guardes o exportes algo.`,
    'pp.r2.a': `Encabezados de los mensajes para una lista más rápida y la agrupación de conversaciones: remitente, asunto, fecha, marcas de leído, destacado y respondido, una vista previa de como máximo 200 caracteres, encabezados de hilos, listas y etiquetas (<code>Message-ID</code>, <code>In-Reply-To</code>, <code>References</code>, <code>List-Id</code>, <code>List-Unsubscribe</code>, palabras clave de IMAP o etiquetas de Gmail, ID de hilo de Gmail) y el veredicto de verificación del remitente`,
    'pp.r2.b': `Un índice local opcional en tu computadora, cifrado con AES-256-GCM. Puedes desactivarlo y borrarlo en Configuración → Privacidad y seguridad.`,
    'pp.r3.a': `Libreta de direcciones local: contactos, grupos, favoritos, notas, fotos de contacto sin datos EXIF y recuentos locales opcionales de destinatarios`,
    'pp.r3.b': `Guardada localmente en <code>contacts/book.bin</code> y <code>contacts/photos/&lt;id&gt;.bin</code>, cifrada con AES-256-GCM bajo su propia clave del almacén de credenciales del sistema (<code>contacts-key</code>). Se puede borrar en Configuración → Privacidad y seguridad → Contactos. Los archivos <code>.vcf</code> exportados son texto plano solo si tú decides guardarlos.`,
    'pp.r4.a': `Contraseñas, contraseñas de aplicación y tokens de inicio de sesión (incluidos los tokens OAuth de Google y Microsoft)`,
    'pp.r4.b': `El almacén de credenciales de tu sistema operativo (Administrador de credenciales de Windows, Llavero de macOS o Secret Service en Linux).`,
    'pp.r5.a': `Configuración de cuentas, firmas, identidades de remitente, reglas de mensajes, remitentes de confianza y preferencias`,
    'pp.r5.b': `Archivos de configuración locales en tu computadora.`,
    'pp.r6.a': `Logotipos de marca de remitentes en caché`,
    'pp.r6.b': `Índice cifrado y archivos de logotipos en <code>logos/</code> en tu computadora, que se pueden borrar en Configuración → Privacidad y seguridad.`,
    'pp.r7.a': `Diagnóstico`,
    'pp.r7.b': `Archivos de registro rotativos sin contenido (<code>mindy.log</code> y <code>mindy.log.1</code>, 512 KiB cada uno, 1 MiB en total), sin nombres de servidor ni contenido de correo.`,
    'pp.data.after': `Al quitar una cuenta en Mindy se borran sus credenciales guardadas y sus datos locales en tu computadora.`,
    'pp.net.h2': `Conexiones de red`,
    'pp.net.lead': `Mindy solo se conecta a:`,
    'pp.net.1': `<strong>Los servidores de tu proveedor de correo</strong> (IMAP y SMTP), para leer, organizar y enviar tu correo.`,
    'pp.net.2': `<strong>Los servidores de inicio de sesión de Google</strong> (accounts.google.com, oauth2.googleapis.com, openidconnect.googleapis.com), solo para cuentas de Gmail agregadas con inicio de sesión de Google, para obtener y renovar tokens de acceso.`,
    'pp.net.3': `<strong>Los servidores de inicio de sesión de Microsoft</strong> (login.microsoftonline.com), solo para cuentas de Microsoft agregadas con inicio de sesión de Microsoft.`,
    'pp.net.4': `<strong>Búsqueda de configuración de correo</strong> para el dominio de una dirección que estás agregando, solo mientras agregas o editas una cuenta.`,
    'pp.net.5': `<strong>Logotipos de remitentes</strong>: para mensajes que tu proveedor ha verificado, Mindy puede buscar el logotipo publicado de la organización remitente (BIMI) o su icono del sitio web. Solo se usa el dominio de la organización; no se envía contenido del mensaje ni la dirección. Puedes desactivarlo.`,
    'pp.net.6': `<strong>Imágenes de firma</strong>: descargas <code>https</code> únicas de las direcciones de imagen dentro de una firma, cuando guardas una firma o ejecutas Optimizar firmas (nunca al leer ni al enviar correo).`,
    'pp.net.7': `<strong>Imágenes remotas de un mensaje</strong>, solo después de que decidas mostrarlas o para un remitente de confianza.`,
    'pp.net.8': `<strong>GitHub</strong>, para buscar actualizaciones de Mindy en las versiones oficiales. Las actualizaciones se instalan solo después de que las confirmes.`,
    'pp.net.after': `La lista técnica completa está en <a href="https://github.com/xmasdv/mindy/blob/main/docs/SECURITY.md#network-destinations">docs/SECURITY.md</a>.`,
    'pp.g.h2': `Datos de usuario de Google`,
    'pp.g.intro': `Cuando agregas una cuenta de Gmail con «Iniciar sesión con Google», Mindy solicita el siguiente permiso:`,
    'pp.g.s1': `<code>https://mail.google.com/</code> — para leer, organizar, eliminar y enviar correo en tu cuenta de Gmail mediante los protocolos IMAP y SMTP, que requieren este alcance.`,
    'pp.g.s2': `<code>openid</code>, <code>email</code>, <code>profile</code> — para identificar con qué cuenta de Google iniciaste sesión y mostrar su dirección y nombre en Mindy.`,
    'pp.g.use': `<strong>Cómo usa Mindy estos datos.</strong> Los datos de usuario de Google se usan solo para ofrecer las funciones de cliente de correo que usas en tu propia computadora: listar, leer, buscar, organizar, eliminar, redactar y enviar tu correo. Los datos viajan solo entre tu computadora y Google.`,
    'pp.g.share': `<strong>Sin transferencia ni compartición.</strong> Mindy no transfiere datos de usuario de Google a los desarrolladores de Mindy ni a terceros, no los usa para publicidad, no los vende y no los usa para entrenar o mejorar modelos de inteligencia artificial o de aprendizaje automático. Ningún humano lee tus datos.`,
    'pp.g.store': `<strong>Almacenamiento y protección.</strong> Los tokens de actualización OAuth de Google se guardan en el almacén de credenciales de tu sistema operativo; los tokens de acceso se mantienen en memoria. El contenido de los mensajes se mantiene solo en memoria, y el índice de encabezados opcional descrito arriba se cifra en tu disco.`,
    'pp.g.th1': `Alcance`,
    'pp.g.th2': `Qué hace Mindy con él`,
    'pp.g.r1': `Inicia sesión en los servidores IMAP y SMTP de Gmail para listar carpetas y mensajes, leer los mensajes que abres, buscar, mover, marcar, archivar, eliminar, guardar borradores y enviar correos que escribes.`,
    'pp.g.r2': `Lee la dirección y el nombre de tu cuenta de Google una sola vez, al iniciar sesión, para identificar la cuenta en Mindy.`,
    'pp.g.sharing': `<strong>Compartición de datos.</strong> Los datos de usuario de Google no se comparten, transfieren ni divulgan a nadie: ni a los desarrolladores de Mindy, ni a proveedores de servicios, ni a anunciantes. Solo se mueven entre tu computadora y los servidores de Google, por TLS.`,
    'pp.g.retention': `<strong>Retención y eliminación.</strong> Los desarrolladores de Mindy no conservan datos de usuario de Google, porque nunca les llegan. En tu computadora, el contenido de los mensajes se descarta al cerrar Mindy; el índice de encabezados cifrado opcional se conserva hasta que lo desactives o lo borres (Configuración → Privacidad y seguridad) o quites la cuenta; los tokens se conservan hasta que quites la cuenta o revoques el acceso. Quitar la cuenta en Mindy borra al instante sus tokens y datos locales.`,
    'pp.g.revoke': `<strong>Revocar el acceso.</strong> Quitar la cuenta en Mindy borra sus tokens de tu computadora. También puedes revocar el acceso de Mindy en cualquier momento en <a href="https://myaccount.google.com/permissions">myaccount.google.com/permissions</a>.`,
    'pp.g.policy': `El uso y la transferencia que hace Mindy de la información recibida de las API de Google cumplen la <a href="https://developers.google.com/terms/api-services-user-data-policy">Política de datos de usuario de los Servicios de API de Google</a>, incluidos los requisitos de Uso limitado.`,
    'pp.kids.h2': `Menores`,
    'pp.kids': `Mindy es un cliente de correo de uso general y no recopila a sabiendas información de nadie, incluidos los menores, porque no recopila ninguna información.`,
    'pp.chg.h2': `Cambios en esta política`,
    'pp.chg': `Los cambios se publican en esta página y en el repositorio público del proyecto, donde cada cambio queda registrado. Si Mindy empieza algún día a manejar datos de una forma nueva, esta página se actualizará antes de publicar esa versión.`,
    'pp.contact.h2': `Contacto`,
    'pp.contact': `Preguntas sobre privacidad: <a href="https://github.com/xmasdv/mindy/issues">abre un issue</a> en GitHub. Problemas de seguridad: sigue <a href="https://github.com/xmasdv/mindy/blob/main/SECURITY.md">SECURITY.md</a>.`
  };

  var root = document.documentElement;
  var body = document.body;

  // Capture the English source once, so switching back restores it exactly.
  var textEls = [].map.call(document.querySelectorAll('[data-i18n]'), function (el) {
    return { el: el, key: el.getAttribute('data-i18n'), en: el.innerHTML };
  });
  var attrEls = [];
  [].forEach.call(document.querySelectorAll('*'), function (el) {
    [].forEach.call(el.attributes, function (a) {
      if (a.name.indexOf('data-i18n-') === 0) {
        var target = a.name.slice('data-i18n-'.length);
        attrEls.push({ el: el, attr: target, key: a.value, en: el.getAttribute(target) });
      }
    });
  });

  function text(key, lang, fallback) {
    return lang === 'es' && ES[key] != null ? ES[key] : fallback;
  }

  /* OS helpers (defined first: translate() uses them) */
  function detectOs() {
    var ua = navigator.userAgent || '';
    // Phones and tablets get the share link instead of an installer (Mindy has no phone app).
    if (/Android|iPhone|iPad|iPod/i.test(ua)) return 'phone';
    // iPadOS 13+ reports a Mac user agent with touch points.
    if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) return 'phone';
    var p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
    if (/Mac/i.test(p) || /Macintosh/.test(ua)) return 'mac';
    if (/Linux|X11/i.test(p) || /Linux|X11/.test(ua)) return 'linux';
    return 'win';
  }
  function isPhone() { return detectOs() === 'phone'; }

  // The undo shortcut shown in the text: ⌘Z on Mac, Ctrl+Z elsewhere.
  function fill(str) {
    var key = detectOs() === 'mac' ? '⌘Z' : 'Ctrl+Z';
    return str.replace(/\{undo\}/g, '<kbd>' + key + '</kbd>');
  }

  // Screenshots: the language decides which set of images to load (light/dark still come from the media query).
  function showShots(lang) {
    [].forEach.call(document.querySelectorAll('[data-shot]'), function (pic) {
      var base = 'shots/' + pic.getAttribute('data-shot') + '-' + lang + '-';
      var img = pic.querySelector('img');
      var src = pic.querySelector('source');
      if (img) img.setAttribute('src', base + 'light.png');
      if (src) src.setAttribute('srcset', base + 'dark.png');
    });
  }

  function setVersion() {
    var v = body.getAttribute('data-version');
    [].forEach.call(document.querySelectorAll('[data-version-text]'), function (el) {
      el.textContent = v;
    });
  }

  function markButtons(lang) {
    [].forEach.call(document.querySelectorAll('.lang [data-lang]'), function (b) {
      b.setAttribute('aria-pressed', String(b.getAttribute('data-lang') === lang));
    });
  }

  function translate(lang) {
    root.setAttribute('lang', lang);
    textEls.forEach(function (t) { t.el.innerHTML = fill(text(t.key, lang, t.en)); });
    attrEls.forEach(function (t) { t.el.setAttribute(t.attr, text(t.key, lang, t.en)); });
    setVersion();
    markButtons(lang);
    showShots(lang);
  }

  function storedLang() {
    try { return localStorage.getItem(STORE_KEY); } catch { return null; }
  }
  function saveLang(lang) {
    try { localStorage.setItem(STORE_KEY, lang); } catch { /* private mode: keep going */ }
  }
  function initialLang() {
    var s = storedLang();
    if (s === 'en' || s === 'es') return s;
    var nav = String(navigator.language || '').toLowerCase();
    var lang = nav.indexOf('es') === 0 ? 'es' : 'en';
    saveLang(lang);
    return lang;
  }

  /* Downloads */
  var current = 'win';

  function assetFor(os) { return os === 'linux' ? 'appimage' : os; }

  function hrefFor(asset) {
    var a = document.querySelector('a[data-asset="' + asset + '"]');
    return a ? a.getAttribute('href') : null;
  }

  function showOs(os) {
    current = os;
    var asset = assetFor(os);
    [].forEach.call(document.querySelectorAll('[data-os-label]'), function (el) {
      el.hidden = el.getAttribute('data-os-label') !== os;
    });
    [].forEach.call(document.querySelectorAll('[data-other]'), function (el) {
      el.hidden = el.getAttribute('data-other') === asset;
    });
    // The visitor's system goes first and is highlighted on the downloads page.
    [].forEach.call(document.querySelectorAll('[data-card]'), function (el) {
      el.classList.toggle('is-current', el.getAttribute('data-card') === os);
    });
    var href = hrefFor(asset);
    if (href) {
      [].forEach.call(document.querySelectorAll('.dl-primary'), function (a) { a.setAttribute('href', href); });
    }
  }

  // Swap every link only when all four assets of one release are found; otherwise keep the pinned 1.6.0 links.
  function updateFromRelease(rel) {
    var version = String((rel && rel.tag_name) || '').replace(/^v/, '');
    if (!/^\d+\.\d+\.\d+$/.test(version) || !rel || !Array.isArray(rel.assets)) return;
    var urls = {};
    var sizes = {};
    Object.keys(SUFFIX).forEach(function (key) {
      var suffix = SUFFIX[key];
      var prefix = 'Mindy_' + version + '_';
      var hit = rel.assets.filter(function (a) {
        return a && typeof a.name === 'string' && a.name.indexOf(prefix) === 0 &&
          a.name.slice(-suffix.length) === suffix &&
          typeof a.browser_download_url === 'string' && a.browser_download_url.indexOf(ORIGIN) === 0;
      })[0];
      if (hit) {
        urls[key] = hit.browser_download_url;
        sizes[key] = hit.size;
      }
    });
    if (Object.keys(urls).length !== Object.keys(SUFFIX).length) return;
    Object.keys(urls).forEach(function (key) {
      [].forEach.call(document.querySelectorAll('a[data-asset="' + key + '"]'), function (a) {
        a.setAttribute('href', urls[key]);
      });
    });
    Object.keys(sizes).forEach(function (key) {
      if (typeof sizes[key] !== 'number') return;
      [].forEach.call(document.querySelectorAll('[data-size-asset="' + key + '"]'), function (el) {
        el.textContent = (sizes[key] / 1e6).toFixed(1) + ' MB';
      });
    });
    body.setAttribute('data-version', version);
    setVersion();
    showOs(current);
  }

  function fetchLatest() {
    if (!window.fetch) return;
    fetch(API, {
      headers: { Accept: 'application/vnd.github+json' },
      cache: 'no-store',
      credentials: 'omit',
      referrerPolicy: 'no-referrer'
    })
      .then(function (r) { if (!r.ok) throw new Error('HTTP ' + r.status); return r.json(); })
      .then(updateFromRelease)
      .catch(function () { /* keep the pinned links */ });
  }

  /* Phones and tablets: no installer, a share link instead */
  function setPhoneMode() {
    root.classList.add('is-phone');
    var share = document.getElementById('share');
    if (!share) return;
    var ok = document.getElementById('share-ok');
    var fail = document.getElementById('share-fail');
    var url = document.getElementById('share-url');

    function show(which) {
      ok.hidden = which !== 'ok';
      fail.hidden = which !== 'fail';
      url.hidden = which !== 'fail';
    }
    function copy() {
      var clip = navigator.clipboard;
      if (!clip || !clip.writeText) { show('fail'); return; }
      clip.writeText(SITE_URL).then(function () { show('ok'); }, function () { show('fail'); });
    }

    share.addEventListener('click', function () {
      if (navigator.share) {
        navigator.share({ title: 'Mindy', url: SITE_URL }).then(function () { show(''); }, function (err) {
          // The user closing the share sheet is not an error; any other failure falls back to copying.
          if (!err || err.name !== 'AbortError') copy();
        });
        return;
      }
      copy();
    });
  }

  /* Init */
  translate(initialLang());

  [].forEach.call(document.querySelectorAll('.lang [data-lang]'), function (b) {
    b.addEventListener('click', function () {
      var lang = b.getAttribute('data-lang');
      saveLang(lang);
      translate(lang);
    });
  });

  if (document.querySelector('[data-asset]')) {
    if (isPhone()) {
      setPhoneMode();
    } else {
      showOs(detectOs());
      fetchLatest();
    }
  }
})();
