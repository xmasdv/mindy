/* Mindy website: EN/ES switch, OS-aware direct downloads, phone share link, optional latest-release links.
   No libraries. The only network call is the GitHub API, and only if it succeeds the links are swapped.
   English is the HTML source; the Spanish dictionary below is applied on top of it. */
(function () {
  'use strict';

  var STORE_KEY = 'mindy-lang';
  var THEME_KEY = 'mindy-theme';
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
    'nav.features': `Funciones`,
    'nav.privacy': `Privacidad`,
    'nav.faq': `Preguntas`,
    'nav.download': `Descargar`,
    'nav.menu': `Menú`,
    'lang.label': `Idioma`,
    'theme.toDark': `Cambiar a modo oscuro`,
    'theme.toLight': `Cambiar a modo claro`,
    'hero.h1': `Todos tus correos en una sola ventana.`,
    'hero.lede': `Mindy reúne Gmail, Outlook, iCloud, Yahoo y el correo de tu negocio en tu computadora. Gratis y sin anuncios.`,
    'hero.watch': `Ver la demo`,
    'alt.hero': `Ventana principal de Mindy: la barra lateral muestra Todas las bandejas y dos cuentas, la lista muestra correos de ambas y el lector a la derecha muestra un correo abierto con las imágenes bloqueadas.`,
    'cap.hero': `Datos de ejemplo.`,
    'tour.h2': `Mira Mindy en acción`,
    'tour.lede': `Todas tus cuentas, reglas, firmas, deshacer envío y temas en un recorrido corto.`,
    'dl.win': `Descargar gratis para Windows`,
    'dl.mac': `Descargar gratis para Mac`,
    'dl.linux': `Descargar gratis para Linux`,
    'reassure': `Tus correos siguen en tu cuenta de siempre. Si lo desinstalas, no pierdes nada.`,
    'dl.version': `Versión`,
    'dl.others': `Otros sistemas:`,
    'hero.video.aria': `Video de recorrido por Mindy`,
    'hero.video.fallback': `Tu navegador no puede reproducir este video. Puedes <a href="video/mindy-tour.mp4">descargar el video</a> directamente.`,
    'phone.note': `Mindy es para tu computadora (Windows, Mac y Linux). Todavía no hay app para celular.`,
    'phone.features': `Ver qué hace Mindy`,
    'share.btn': `Compartir el link`,
    'share.ok': `Link copiado`,
    'share.fail': `Copia esta dirección:`,
    'works.h2': `Mindy funciona con el correo que ya usas`,
    'works.lede': `Cuentas personales y de trabajo, lado a lado.`,
    'prov.work': `Microsoft 365 para el trabajo`,
    'prov.domain': `El correo de tu propio dominio o hosting`,
    'every.h2': `Una sola bandeja para todas tus cuentas`,
    'every.lede': `Todas tus bandejas juntas. Busca en todas tus cuentas a la vez y recibe un aviso cuando llegue correo nuevo.`,
    'more.h2': `Mindy hace mucho más`,
    'more.btn': `Mira todo lo que hace Mindy`,
    'alt.search': `Mindy buscando en todas las cuentas a la vez: 14 resultados para «planning» de todas las cuentas en una sola lista.`,
    'priv.h2': `Tus correos, seguros en tu servidor. Siempre.`,
    'priv.1': `<strong>Sin intermediarios.</strong> Mindy conecta tu computadora directo con tu proveedor, sin servidores en el medio. A diferencia de Outlook o Thunderbird, no descarga copias de tus mensajes ni adjuntos en tu disco: solo los muestra mientras los lees.`,
    'priv.2': `<strong>Sin anuncios.</strong> Es gratis, sin publicidad y de código abierto para que todo el mundo pueda ver cómo funciona.`,
    'priv.3': `<strong>Sin rastreo.</strong> No recolectamos ni analizamos tu actividad. Las imágenes quedan bloqueadas hasta que tú las permitas, y los rastreadores detectados se bloquean siempre.`,
    'priv.link': `Lee la política de privacidad`,
    'mist.h2': `Mindy te protege de los errores`,
    'mist.1': `<strong>Deshacer envío.</strong> Cancela un correo durante 5 segundos después de presionar Enviar.`,
    'mist.2': `<strong>Deshacer un movimiento o una eliminación.</strong> Presiona {undo} para recuperarlo.`,
    'mist.3': `<strong>Avisos.</strong> Mindy te avisa de remitentes falsos y enlaces sospechosos.`,
    'alt.reply': `La caja de respuesta de Mindy abierta debajo del mensaje que lees, encima del mensaje original.`,
    'alt.mistakes': `Barra de Deshacer envío de 5 segundos en la parte inferior de Mindy para recuperar un correo antes de que salga.`,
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
    'cta.h2': `Listo cuando tú lo estés. Prueba Mindy.`,
    'cta.lede': `Descarga gratis. Funciona en Windows, Mac y Linux.`,
    'foot.label': `Pie de página`,
    'foot.text': `Mindy · gratis y de código abierto`,
    'foot.help': `Ayuda: soporte@mindy.email`,
    'foot.privacy': `Política de privacidad`,
    'foot.source': `Código fuente`,
    'dlp.title': `Descargar Mindy — Cliente de correo gratuito para Windows, Mac y Linux`,
    'dlp.desc': `Descarga Mindy gratis para Windows, Mac o Linux. Cliente de correo de código abierto para Gmail, Outlook, iCloud, Yahoo e IMAP, sin anuncios ni rastreo.`,
    'dlp.h1': `Descargar Mindy`,
    'dlp.lede': `Gratis y de código abierto. Versión <span data-version-text>1.7.1</span>.`,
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
    'dl.warn.q': `¿Windows o Mac muestra un aviso de seguridad?`,
    'dl.warn.a': `Mindy es gratuito y de código abierto, y sus instaladores todavía no tienen firma comercial. En Windows SmartScreen, haz clic en <strong>Más información</strong> → <strong>Ejecutar de todas formas</strong>. En Mac, abre <strong>Ajustes del Sistema → Privacidad y seguridad</strong> y haz clic en <strong>Abrir de todos modos</strong>.`,
    'whats.h2': `Novedades de la versión 1.7`,
    'whats.1': `Nuevo ícono turquesa en la app, barra de tareas, bandeja y notificaciones de Windows, menús verticales ⋮ más claros y botones más grandes de estrella y eliminar en cada correo.`,
    'whats.2': `Editor de firmas visual o en HTML para insertar o reemplazar imágenes desde tu disco, clic en toda la tarjeta para editar y selector siempre visible en Mensaje nuevo.`,
    'whats.3': `Barra del lector adaptable que muestra acciones cuando hay espacio, {print} para imprimir y un aviso claro en la ventana principal cuando hay una versión nueva.`,
    'whats.4': `Las conversaciones ahora se mantienen sincronizadas con tu servidor, muestran destinatarios en Enviados y Borradores y funcionan con el filtro de adjuntos.`,
    'whats.all': `Todos los cambios`,
    'os.h2': `Código abierto`,
    'os.text': `Mindy se publica bajo licencia MIT. Su código es público para que cualquiera pueda leerlo, revisarlo y mejorarlo.`,
    'os.btn': `Ver el código en GitHub`,
    'os.versions': `Todas las versiones`,
    'pp.title': `Mindy — Política de privacidad`,
    'pp.desc': `Política de privacidad de Mindy: sin telemetría, sin anuncios ni recopilación de datos. Tu correo viaja directo entre tu computadora y tu proveedor.`,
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
    'pp.contact': `Preguntas sobre privacidad: <a href="https://github.com/xmasdv/mindy/issues">abre un issue</a> en GitHub. Problemas de seguridad: sigue <a href="https://github.com/xmasdv/mindy/blob/main/SECURITY.md">SECURITY.md</a>.`,
    'ft.title': `Todo lo que puede hacer Mindy — Funciones`,
    'ft.desc': `Descubre todo lo que Mindy hace sin tecnicismos: bandeja unificada, organización rápida, reglas, firmas, respuestas seguras, contactos privados, bloqueo de rastreadores y temas.`,
    'ft.h1': `Todo lo que puede hacer Mindy`,
    'ft.lede': `Cada función explicada en palabras claras, con capturas reales de la app.`,
    'ft.jump.label': `Secciones de funciones`,
    'ft.jump.b1': `Todas tus cuentas`,
    'ft.jump.b2': `Organizar`,
    'ft.jump.b8': `Reglas y firmas`,
    'ft.jump.b3': `Leer`,
    'ft.jump.b4': `Escribir`,
    'ft.jump.b5': `Buscar`,
    'ft.jump.b6': `Privacidad`,
    'ft.jump.b7': `A tu manera`,
    'ft.b1.h2': `Todos tus correos en un solo lugar con Mindy`,
    'ft.b1.lede': `Tu Gmail personal, Outlook, iCloud, Yahoo, Microsoft 365 del trabajo o tu propio dominio, lado a lado en una sola ventana.`,
    'ft.b1.c1.alt': `Lista de mensajes de la bandeja unificada mostrando una pequeña etiqueta de color junto a cada correo.`,
    'ft.b1.c1.h3': `Etiqueta de cuenta en cada correo`,
    'ft.b1.c1.p': `En Todas las bandejas, cada mensaje muestra una pequeña etiqueta de color para saber al instante a qué cuenta llegó.`,
    'ft.b1.c2.alt': `Barra lateral de Mindy con vistas rápidas de Favoritos (Todas las bandejas, No leídos, Destacados), botón para contraerla y carpetas de cuentas.`,
    'ft.b1.c2.h3': `Favoritos, carpetas y barra lateral`,
    'ft.b1.c2.p': `Entra directo a Favoritos (Todas las bandejas, No leídos, Destacados), recorre las carpetas de cada cuenta o contrae la barra lateral cuando quieras más espacio.`,
    'ft.b2.h2': `Organiza en segundos`,
    'ft.b2.lede': `Limpia tu bandeja rápido y sin miedo a hacer clic donde no debías.`,
    'ft.b2.c1.alt': `Lista de mensajes con varios correos seleccionados, filtros rápidos (Todos, No leídos, Destacados) y botones de acción en lote.`,
    'ft.b2.c1.h3': `Selecciona varios mensajes a la vez`,
    'ft.b2.c1.p': `Marca varios correos o usa los filtros rápidos (Todos, No leídos, Destacados) para archivar, mover, marcar como leídos o eliminar en un solo paso.`,
    'ft.b2.c2.alt': `Menú contextual al hacer clic derecho sobre un mensaje con opciones para responder, reenviar, destacar, marcar como no leído, mover, exportar y eliminar.`,
    'ft.b2.c2.h3': `Clic derecho para actuar al instante`,
    'ft.b2.c2.p': `Responde, reenvía, destaca, marca como no leído, mueve a cualquier carpeta o cuenta, exporta o elimina directo desde la lista. Al pasar el cursor también aparecen botones rápidos y cómodos para destacar o eliminar.`,
    'ft.b2.c3.alt': `Barra de aviso en la parte inferior de Mindy con el botón Deshacer después de mover o eliminar un mensaje.`,
    'ft.b2.c3.h3': `Deshaz cualquier movimiento o eliminación`,
    'ft.b2.c3.p': `¿Moviste o borraste el correo equivocado? Haz clic en Deshacer en el aviso o presiona {undo} para recuperarlo al instante.`,
    'ft.b8.h2': `Reglas, firmas personalizadas y mover entre cuentas en Mindy`,
    'ft.b8.lede': `Automatiza cómo se ordena tu correo entrante, personaliza tus firmas por cuenta y mueve mensajes entre cuentas.`,
    'ft.b8.c1.alt': `Configuración de Mindy mostrando el formulario para crear una regla nueva con nombre, condiciones y acciones.`,
    'ft.b8.c1.h3': `Crea reglas automáticas`,
    'ft.b8.c1.p': `Crea reglas por remitente, destinatario o asunto para mover, destacar o marcar como leídos los mensajes nuevos de forma automática. Las reglas se ejecutan mientras Mindy está abierta.`,
    'ft.b8.c2.alt': `Configuración de Mindy en Redacción mostrando firmas personalizadas, selectores de firma predeterminada para mensajes nuevos y respuestas, e identidades de remitente.`,
    'ft.b8.c2.h3': `Crea firmas personalizadas`,
    'ft.b8.c2.p': `Diseña firmas visuales o en HTML para cada cuenta, elige firmas distintas por defecto para mensajes nuevos y respuestas y guarda las imágenes en local.`,
    'ft.b8.c3.alt': `Menú contextual Mover a en la bandeja unificada mostrando carpetas de dos cuentas de correo distintas.`,
    'ft.b8.c3.h3': `Mueve correos entre cuentas`,
    'ft.b8.c3.p': `Mueve cualquier mensaje de una cuenta de correo directo a una carpeta de otra cuenta, desde el menú de clic derecho o arrastrándolo.`,
    'ft.b3.h2': `Lee con comodidad`,
    'ft.b3.lede': `Conversaciones claras, una ventana aparte cuando la necesitas y formas simples de guardar o imprimir.`,
    'ft.b3.c1.alt': `Lector de mensajes mostrando una conversación agrupada con varias respuestas.`,
    'ft.b3.c1.h3': `Conversaciones agrupadas y ventanas aparte`,
    'ft.b3.c1.p': `Sigue todas las respuestas en un solo hilo ordenado, o abre cualquier mensaje en su propia ventana para leerlo aparte.`,
    'ft.b3.c2.alt': `Barra de herramientas adaptable con menú de opciones adicionales mostrando Imprimir, Guardar como PDF y Exportar.`,
    'ft.b3.c2.h3': `Barra adaptable, imprimir y guardar`,
    'ft.b3.c2.p': `Los botones se adaptan a tu ventana y se agrupan en ⋮ si hay poco espacio. Presiona {print} para imprimir o guardar como PDF, exporta en .eml o abre enlaces mailto: y archivos .eml directo en Mindy.`,
    'ft.b4.h2': `Escribe y responde sin miedo`,
    'ft.b4.lede': `Responde justo debajo del mensaje que lees, con una red de seguridad por si cambias de opinión.`,
    'ft.b4.c1.alt': `Editor de respuesta integrado debajo del mensaje leído, con selector de identidad de remitente y firma.`,
    'ft.b4.c1.h3': `Respuesta integrada, firmas e identidades`,
    'ft.b4.c1.p': `Lee el mensaje original mientras escribes. Elige desde qué dirección o alias enviar y agrega tu firma automáticamente.`,
    'ft.b4.c2.alt': `Aviso de envío con botón para deshacer el envío durante 5 segundos.`,
    'ft.b4.c2.h3': `5 segundos para deshacer el envío`,
    'ft.b4.c2.p': `¿Viste un error o olvidaste adjuntar un archivo justo al presionar Enviar? Tienes 5 segundos para cancelar y seguir editando.`,
    'ft.b5.h2': `Encuentra todo y a todos`,
    'ft.b5.lede': `Busca en todas tus cuentas a la vez y guarda una libreta de contactos privada en tu computadora.`,
    'ft.b5.c1.alt': `Barra de búsqueda global mostrando correos coincidentes de varias cuentas en una sola lista.`,
    'ft.b5.c1.h3': `Búsqueda global en todas tus cuentas`,
    'ft.b5.c1.p': `Escribe un nombre, asunto o palabra una sola vez y mira los resultados de todas tus cuentas en una sola lista.`,
    'ft.b5.c2.alt': `Libreta de contactos local de Mindy mostrando detalles del contacto, grupos, notas y opciones para importar o exportar.`,
    'ft.b5.c2.h3': `Contactos privados en tu computadora`,
    'ft.b5.c2.p': `Guarda personas, grupos, notas y fotos en una libreta local cifrada, e importa o exporta archivos .vcf estándar cuando quieras.`,
    'ft.b6.h2': `Privacidad y seguridad a la vista`,
    'ft.b6.lede': `Mindy te protege en silencio y te avisa con claridad cuando algo no cuadra.`,
    'ft.b6.c1.alt': `Barra de privacidad en un mensaje mostrando imágenes bloqueadas, rastreadores detectados bloqueados y estado de remitente verificado.`,
    'ft.b6.c1.h3': `Imágenes bloqueadas, rastreadores fuera y remitentes verificados`,
    'ft.b6.c1.p': `Las imágenes remotas quedan bloqueadas hasta que las permitas o confíes en el remitente, los rastreadores detectados siempre se bloquean incluso si muestras imágenes, y los remitentes verificados muestran una marca mientras los nombres falsos activan una alerta.`,
    'ft.b6.c2.alt': `Diálogo de confirmación ante un enlace sospechoso mostrando la dirección real de destino antes de abrirlo.`,
    'ft.b6.c2.h3': `Alerta de enlaces sospechosos y resguardo local`,
    'ft.b6.c2.p': `Si un enlace intenta ocultar su destino real, Mindy se detiene y te pregunta antes de abrirlo. Tus mensajes y adjuntos quedan en tu servidor de correo sin copias permanentes en tu disco, y tus contraseñas viven en el almacén seguro de tu computadora.`,
    'ft.b7.h2': `Adapta Mindy a tu manera`,
    'ft.b7.lede': `Elige un aspecto, usa tus atajos de teclado y recibe avisos como prefieras.`,
    'ft.b7.c1.alt': `Configuración de apariencia de Mindy mostrando los temas Claro, Oscuro, Aire, Brisa y Cristal.`,
    'ft.b7.c1.h3': `Cinco temas, atajos conocidos y tu idioma`,
    'ft.b7.c1.p': `Cambia entre Claro, Oscuro, Aire, Brisa y Cristal (translúcido en Windows 11). Elige atajos estilo Outlook o Gmail, usa Mindy en inglés o español, recibe notificaciones de escritorio (con acciones rápidas en Windows) y entérate cuando hay una nueva versión disponible.`,
    'ft.cta.btn': `Descargar Mindy`
  };

  var root = document.documentElement;
  var body = document.body;
  var isHttp = /^https?:$/i.test(location.protocol);
  var onEsRoute = /^\/es(\/|$)/.test(location.pathname);

  // Capture the English source once (on EN routes), so switching back restores it exactly.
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

  // Keyboard shortcuts shown in the text: ⌘ on Mac, Ctrl+ elsewhere.
  function fill(str) {
    var mac = detectOs() === 'mac';
    return str
      .replace(/\{undo\}/g, '<kbd>' + (mac ? '⌘Z' : 'Ctrl+Z') + '</kbd>')
      .replace(/\{print\}/g, '<kbd>' + (mac ? '⌘P' : 'Ctrl+P') + '</kbd>');
  }

  function applyMacShortcuts() {
    if (detectOs() !== 'mac') return;
    textEls.forEach(function (t) {
      var html = t.el.innerHTML;
      if (html.indexOf('<kbd>Ctrl+Z</kbd>') !== -1 || html.indexOf('<kbd>Ctrl+P</kbd>') !== -1) {
        t.el.innerHTML = html
          .replace(/<kbd>Ctrl\+Z<\/kbd>/g, '<kbd>⌘Z</kbd>')
          .replace(/<kbd>Ctrl\+P<\/kbd>/g, '<kbd>⌘P</kbd>');
      }
    });
  }

  var activeLang = onEsRoute ? 'es' : 'en';
  var activeTheme = root.getAttribute('data-theme') === 'dark' ? 'dark' : 'light';

  function saveTheme(theme) {
    try { localStorage.setItem(THEME_KEY, theme); } catch { /* private mode: keep going */ }
  }

  function syncThemeButton() {
    var btn = document.getElementById('theme-toggle');
    if (!btn) return;
    var isDark = activeTheme === 'dark';
    var key = isDark ? 'theme.toLight' : 'theme.toDark';
    var fallback = isDark ? 'Switch to light mode' : 'Switch to dark mode';
    var label = text(key, activeLang, fallback);
    btn.setAttribute('aria-pressed', String(isDark));
    btn.setAttribute('aria-label', label);
    btn.setAttribute('title', label);
  }

  // Screenshots follow the active language and chosen theme (light is the default).
  function showShots(lang, theme) {
    var mode = theme || activeTheme;
    var assetPrefix = isHttp ? '/' : '';
    [].forEach.call(document.querySelectorAll('[data-shot]'), function (pic) {
      var base = assetPrefix + 'shots/' + pic.getAttribute('data-shot') + '-' + lang + '-';
      var img = pic.querySelector('img');
      if (img) img.setAttribute('src', base + (mode === 'dark' ? 'dark.webp' : 'light.webp'));
    });
    [].forEach.call(document.querySelectorAll('video[data-poster]'), function (vid) {
      var posterBase = vid.getAttribute('data-poster').replace(/^\/+/, '');
      vid.setAttribute('poster', assetPrefix + posterBase + '-' + lang + '.webp');
    });
  }

  function applyTheme(theme, persist) {
    activeTheme = theme === 'dark' ? 'dark' : 'light';
    if (activeTheme === 'dark') root.setAttribute('data-theme', 'dark');
    else root.removeAttribute('data-theme');
    if (persist) saveTheme(activeTheme);
    syncThemeButton();
    showShots(activeLang, activeTheme);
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
    activeLang = lang;
    root.setAttribute('lang', lang);
    textEls.forEach(function (t) { t.el.innerHTML = fill(text(t.key, lang, t.en)); });
    attrEls.forEach(function (t) { t.el.setAttribute(t.attr, text(t.key, lang, t.en)); });
    setVersion();
    markButtons(lang);
    syncThemeButton();
    showShots(lang, activeTheme);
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
    if (a) return a.getAttribute('href');
    var v = body.getAttribute('data-version');
    if (v && SUFFIX[asset]) return ORIGIN + 'v' + v + '/Mindy_' + v + SUFFIX[asset];
    return null;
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

  // Swap every link only when all four assets of one release are found; otherwise keep the pinned links.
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

  function routeForLang(lang) {
    var path = location.pathname || '/';
    var base = path.replace(/^\/es(?=\/|$)/, '') || '/';
    var clean = base === '/index.html' ? '/' : base.replace(/\.html$/, '');
    var target = lang === 'es' ? (clean === '/' ? '/es/' : '/es' + clean) : clean;
    return target + location.search + location.hash;
  }

  /* Init */
  if (onEsRoute) {
    activeLang = 'es';
    root.setAttribute('lang', 'es');
    setVersion();
    markButtons('es');
    applyTheme(activeTheme, false);
    applyMacShortcuts();
  } else {
    translate(initialLang());
  }

  var themeBtn = document.getElementById('theme-toggle');
  if (themeBtn) {
    themeBtn.addEventListener('click', function () {
      applyTheme(activeTheme === 'dark' ? 'light' : 'dark', true);
    });
  }

  [].forEach.call(document.querySelectorAll('.lang [data-lang]'), function (b) {
    b.addEventListener('click', function () {
      var lang = b.getAttribute('data-lang');
      saveLang(lang);
      if (isHttp && ((lang === 'es' && !onEsRoute) || (lang === 'en' && onEsRoute))) {
        location.assign(routeForLang(lang));
        return;
      }
      if (!onEsRoute) {
        translate(lang);
      }
    });
  });

  if (document.querySelector('[data-asset], .dl-primary')) {
    if (isPhone()) {
      setPhoneMode();
    } else {
      showOs(detectOs());
      fetchLatest();
    }
  }
})();
