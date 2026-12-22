/* Mindy website: EN/ES switch, OS-aware direct downloads, optional latest-release links.
   No libraries. The only network call is the GitHub API, and only if it succeeds the links are swapped.
   English is the HTML source; the Spanish dictionary below is applied on top of it. */
(function () {
  'use strict';

  var STORE_KEY = 'mindy-lang';
  var API = 'https://api.github.com/repos/xmasdv/mindy/releases/latest';
  var ORIGIN = 'https://github.com/xmasdv/mindy/releases/download/';
  var SUFFIX = { win: '_x64-setup.exe', mac: '_universal.dmg', appimage: '_amd64.AppImage', deb: '_amd64.deb' };

  var ES = {
    'meta.title': `Mindy: todas tus cuentas de correo en una sola ventana`,
    'meta.desc': `Mindy es una app de correo gratuita para tu computadora. Gmail, Outlook, iCloud, Yahoo y tu correo de trabajo en una sola ventana. Tu correo va directo a tu proveedor, sin ningún servidor de Mindy en medio.`,
    'skip': `Ir al contenido`,
    'nav.label': `Secciones de la página`,
    'nav.features': `Funciones`,
    'nav.new': `Novedades`,
    'nav.privacy': `Privacidad`,
    'nav.google': `Inicio de sesión con Google`,
    'nav.download': `Descargar`,
    'lang.label': `Idioma`,
    'hero.h1': `Todas tus cuentas de correo, en una sola ventana.`,
    'hero.lede': `Mindy es una app de correo gratuita para tu computadora. Gmail, Outlook, iCloud, Yahoo y tu correo de trabajo, lado a lado. Tu correo va directo a tu proveedor, sin ningún servidor de Mindy en medio.`,
    'dl.win': `Descargar para Windows`,
    'dl.mac': `Descargar para Mac`,
    'dl.linux': `Descargar para Linux`,
    'dl.version': `Versión`,
    'trust': `Gratis. Sin anuncios. Sin cuenta. Código abierto.`,
    'trust.short': `Gratis. Sin anuncios. Sin cuenta. Código abierto.`,
    'note.win': `Windows puede decir «Windows protegió tu PC». Pulsa <strong>Más información</strong> y luego <strong>Ejecutar de todas formas</strong>. Pasa porque el instalador todavía no está firmado.`,
    'note.mac': `macOS pregunta una sola vez. Abre <strong>Ajustes del Sistema → Privacidad y seguridad</strong> y pulsa <strong>Abrir de todas formas</strong>.`,
    'note.linux': `Mindy guarda tus contraseñas en un llavero como GNOME Keyring o KWallet, así que una de esas apps debe estar en ejecución.`,
    'note.google': `<strong>Gmail:</strong> Se abre la página de Google para que inicies sesión. Mindy nunca ve tu contraseña. Google te va a mostrar un aviso mientras termina de revisar Mindy. Cuando veas «Google no verificó esta app»: pulsa <strong>Configuración avanzada</strong>, luego <strong>Ir a Mindy (no es seguro)</strong> y acepta el permiso para tus correos.`,
    'note.after': `Después de instalarlo, Mindy busca actualizaciones y te pregunta antes de instalarlas.`,
    'dl.others': `Otros sistemas`,
    'alt.hero': `La ventana principal de Mindy: la barra lateral muestra Todas las bandejas y dos cuentas con sus carpetas. La lista de mensajes del centro muestra correos de ambas cuentas, y el lector de la derecha muestra un mensaje abierto con las imágenes remotas bloqueadas.`,
    'cap.hero': `Datos de ejemplo.`,
    'strip.1': `Una bandeja para cada cuenta`,
    'strip.2': `Busca en todas las cuentas a la vez`,
    'strip.3': `Rastreadores detectados, bloqueados`,
    'strip.4': `Ctrl+Z para deshacer`,
    'strip.5': `Inglés y español`,
    'reply.h2': `Responde justo donde lees.`,
    'reply.lede': `Responde debajo del mensaje que estás leyendo, o ábrelo en su propia ventana. Tienes cinco segundos para cancelar un envío después de pulsar Enviar.`,
    'alt.reply': `La respuesta en línea de Mindy: el editor de respuesta aparece en el panel de lectura, encima del mensaje original, con el remitente y el asunto.`,
    'look.h2': `Hazlo tuyo.`,
    'look.lede': `Elige Claro, Oscuro, Sistema, Brisa, Aire o Cristal. Escoge una lista de mensajes espaciosa o compacta, y pon el panel de lectura a la derecha, abajo o fuera de la vista.`,
    'alt.settings': `Ajustes abierto en Apariencia, con las opciones de tema Sistema, Claro, Oscuro, Brisa, Aire y Cristal, además de la densidad de la lista de mensajes y la posición del panel de lectura.`,
    'hl.h2': `Lo más destacado`,
    'hl.conv.t': `Conversaciones completas`,
    'hl.conv.d': `Sigue un intercambio completo como una sola conversación. Es opcional, así que puedes mantener la lista clásica.`,
    'hl.undo.t': `Corrige tus errores`,
    'hl.undo.d': `Ctrl+Z deshace en esta sesión un movimiento, un archivado, un envío a correo no deseado o una eliminación. Deshacer envío te da cinco segundos.`,
    'hl.search.t': `Busca en todas las cuentas a la vez`,
    'hl.search.d': `Una sola búsqueda abarca todas tus cuentas. Afínala por remitente, fecha, no leídos o adjuntos.`,
    'hl.contacts.t': `Una libreta de direcciones privada`,
    'hl.contacts.d': `Cifrada en tu computadora y nunca se sube. Haz clic en un nombre para escribir, llamar o iniciar una videollamada.`,
    'hl.notify.t': `Avisos con los que puedes actuar`,
    'hl.notify.d': `En Windows, responde, marca o elimina directamente desde el aviso de correo nuevo.`,
    'hl.security.t': `Rastreadores ocultos bloqueados`,
    'hl.security.d': `Las imágenes remotas esperan tu permiso. Los rastreadores detectados siguen bloqueados, incluso si muestras las imágenes.`,
    'why.h2': `Por qué cambiarte a Mindy`,
    'why.1': `Tu correo va directo a tu proveedor. No hay ningún servidor de Mindy en medio.`,
    'why.2': `Los mensajes completos no se guardan en disco. La lista de carga rápida opcional está cifrada, y puedes borrarla.`,
    'why.3': `El bloqueo de rastreadores, la verificación de remitentes y las advertencias de enlaces vienen integrados.`,
    'why.4': `Distintos proveedores comparten una bandeja y una búsqueda. Arrastra correos entre cuentas.`,
    'why.5': `Los errores se pueden deshacer: deshacer envío, deshacer movimientos y una confirmación antes de cualquier eliminación definitiva.`,
    'why.6': `Una libreta de direcciones privada que abre llamadas, videollamadas y WhatsApp con un clic.`,
    'why.7': `Los atajos al estilo Outlook y al estilo Gmail facilitan el cambio.`,
    'why.8': `El código es público, y las actualizaciones se instalan solo cuando tú lo aceptas.`,
    'features.h2': `Todo lo que hace Mindy`,
    'features.lede': `Agrupado por lo que haces con el correo. Cada función está en Mindy 1.6.`,
    'jump.label': `Grupos de funciones`,
    'jump.1': `Cuentas`,
    'jump.2': `Bandeja`,
    'jump.3': `Lectura`,
    'jump.4': `Redacción`,
    'jump.5': `Organización`,
    'jump.6': `Búsqueda`,
    'jump.7': `Contactos`,
    'jump.8': `Avisos`,
    'jump.9': `Seguridad`,
    'jump.10': `Apariencia`,
    'jump.11': `Teclado`,
    'jump.12': `Plataformas`,
    'grp.accounts': `Cuentas e inicio de sesión`,
    'grp.inbox': `Bandeja y navegación`,
    'grp.reading': `Lectura`,
    'grp.writing': `Redacción y envío`,
    'grp.organizing': `Organización`,
    'grp.search': `Búsqueda`,
    'grp.contacts': `Contactos`,
    'grp.notify': `Avisos y bandeja del sistema`,
    'grp.security': `Seguridad y privacidad`,
    'grp.appearance': `Apariencia y comodidad`,
    'grp.keyboard': `Teclado`,
    'grp.platforms': `Plataformas y actualizaciones`,
    'i.accounts.1': `Correo de trabajo y de la escuela con Microsoft 365.`,
    'i.accounts.2': `Inicia sesión en la página de Google o de Microsoft. Mindy nunca ve esa contraseña.`,
    'i.accounts.3': `Escribe tu dirección y Mindy encuentra la configuración por ti.`,
    'i.accounts.4': `Pasos claros cuando un proveedor pide una contraseña de aplicación.`,
    'i.inbox.1': `Todo tu correo no leído y destacado, de todas tus bandejas.`,
    'i.inbox.2': `Filtros rápidos para no leídos, destacados y correos con adjuntos.`,
    'i.inbox.3': `Las listas aparecen de inmediato y luego se actualizan.`,
    'i.inbox.4': `Una cuenta lenta no retrasa a las demás.`,
    'i.reading.1': `Haz doble clic en un mensaje para abrirlo en su propia ventana.`,
    'i.reading.2': `Los correos se adaptan al modo oscuro. Los colores originales están a un clic.`,
    'i.reading.3': `Amplía el texto del mensaje del 50 % al 300 %.`,
    'i.reading.4': `Los boletines conservan su diseño.`,
    'i.reading.5': `Abre o guarda los adjuntos.`,
    'i.writing.1': `Redacta varios correos a la vez, cada uno en su propia ventana.`,
    'i.writing.2': `Los borradores se guardan solos en tu cuenta.`,
    'i.writing.3': `Negrita, listas, enlaces y citas.`,
    'i.writing.4': `Pega capturas de pantalla y cambia su tamaño, o arrastra archivos para adjuntarlos (25 MB en total).`,
    'i.writing.5': `Varias firmas con imágenes, y una predeterminada para cada cuenta.`,
    'i.writing.6': `Envía desde tus otras direcciones, si tu proveedor lo permite.`,
    'i.writing.7': `Sugiere personas mientras escribes, empezando por aquellas a las que más escribes.`,
    'i.organizing.1': `Crea una regla haciendo clic derecho en un mensaje, y aplícala a correos que ya tienes.`,
    'i.organizing.2': `Arrastra mensajes a cualquier carpeta, incluso una de otra cuenta.`,
    'i.organizing.3': `Actúa sobre muchos mensajes a la vez.`,
    'i.organizing.4': `Archiva, destaca, marca como spam o rescata correos buenos del Correo no deseado.`,
    'i.organizing.5': `Destaca o elimina un mensaje pasando el cursor sobre su fila.`,
    'i.organizing.6': `Crea, renombra, mueve, vacía y elimina carpetas.`,
    'i.organizing.7': `Siempre pide confirmación antes de una eliminación definitiva.`,
    'i.search.1': `Filtra por remitente, fecha, no leídos o adjuntos.`,
    'i.search.2': `Busca solo en tus bandejas, o en todas las carpetas.`,
    'i.contacts.1': `Haz clic en un nombre para escribir, llamar, iniciar una videollamada de Teams o Meet, o abrir WhatsApp.`,
    'i.contacts.2': `Importa contactos de Google, Outlook o un archivo de contactos, con vista previa y manejo de duplicados.`,
    'i.contacts.3': `Favoritos, personas frecuentes, grupos y fotos.`,
    'i.contacts.4': `Los nombres guardados aparecen en todo tu correo.`,
    'i.notify.1': `Avisos de correo nuevo con remitente, asunto y vista previa.`,
    'i.notify.2': `Sigue atento al correo aunque cierres la ventana.`,
    'i.notify.3': `Contador de no leídos en la barra de tareas de Windows o en el Dock de Mac (no en Linux).`,
    'i.security.1': `Las imágenes remotas siguen bloqueadas hasta que las permitas.`,
    'i.security.2': `Avisa cuando un enlace lleva a un sitio distinto del que dice.`,
    'i.security.3': `Bloquea la apertura de adjuntos peligrosos.`,
    'i.security.4': `En Windows, los adjuntos pasan una revisión de seguridad del sistema.`,
    'i.security.5': `Las contraseñas se guardan en la bóveda segura de tu sistema.`,
    'i.appearance.1': `Lista de mensajes espaciosa o compacta.`,
    'i.appearance.2': `Panel de lectura a la derecha, abajo u oculto.`,
    'i.appearance.3': `Inglés y español de Latinoamérica, con cambio instantáneo.`,
    'i.appearance.4': `El aspecto translúcido de Cristal funciona solo en Windows 11.`,
    'i.keyboard.1': `Atajos al estilo Outlook o al estilo Gmail.`,
    'i.platforms.1': `Windows, Mac y Linux. Gratis y de código abierto.`,
    'i.platforms.2': `Busca actualizaciones e instálalas solo cuando tú lo aceptes.`,
    'more.h3': `Y mucho más`,
    'm.1': `Reconecta un inicio de sesión vencido sin perder reglas ni firmas.`,
    'm.2': `Renombra, edita y arrastra cuentas para ordenarlas.`,
    'm.3': `Los cambios en una cuenta se prueban antes de guardarse.`,
    'm.4': `Mensajes agrupados en Hoy, Ayer y Esta semana.`,
    'm.5': `La barra lateral se contrae a iconos.`,
    'm.6': `Las carpetas muy grandes siguen siendo rápidas.`,
    'm.7': `Tú decides cuándo un mensaje cuenta como leído.`,
    'm.8': `Imprime o guarda un mensaje como PDF.`,
    'm.9': `Guarda un correo como archivo, o abre uno guardado en tu computadora.`,
    'm.10': `Firmas predeterminadas distintas para mensajes nuevos y respuestas.`,
    'm.11': `Recorta o quita el texto citado.`,
    'm.12': `Agrega un grupo de contactos completo a un mensaje.`,
    'm.13': `Los reenvíos conservan sus adjuntos.`,
    'm.14': `Marca direcciones no válidas, y pregunta antes de reenviar tras un error incierto.`,
    'm.15': `Los enlaces de correo en sitios web abren un mensaje listo para enviar. Nunca se envía nada solo.`,
    'm.16': `Reconoce Papelera, Enviados y otras carpetas especiales en siete idiomas, o te deja elegirlas.`,
    'm.17': `Marca como leída una carpeta completa.`,
    'm.18': `Un menú completo al hacer clic derecho.`,
    'm.19': `Los contactos y mensajes que coinciden aparecen mientras escribes.`,
    'm.20': `Ve todo el correo con una persona desde su tarjeta de contacto.`,
    'm.21': `Varios correos y teléfonos por contacto, además de cumpleaños, direcciones y notas.`,
    'm.22': `Cuenta regresiva de cumpleaños y correos recientes en cada contacto.`,
    'm.23': `Puede ofrecer guardar a personas nuevas después de responderles (desactivado por defecto).`,
    'm.24': `Agrega una dirección nueva a alguien que ya conoces.`,
    'm.25': `Exporta tus contactos o bórralos todos.`,
    'm.26': `En Windows, varios correos nuevos se convierten en un solo aviso resumen.`,
    'm.27': `Activa o desactiva los sonidos de aviso, y envía un aviso de prueba.`,
    'm.28': `Revisa al instante, o cada 1 a 10 minutos por cuenta.`,
    'm.29': `Inicia con Windows.`,
    'm.30': `Muestra siempre las imágenes de remitentes de confianza. Las imágenes nunca se cargan en Correo no deseado.`,
    'm.31': `La lista de carga rápida está cifrada. Puedes borrarla o desactivarla.`,
    'm.32': `Logotipos de marca para remitentes verificados, que puedes desactivar.`,
    'm.33': `La ventana se abre donde la dejaste.`,
    'm.34': `Pulsa ? para ver todos los atajos.`,
    'm.35': `Los atajos actúan sobre toda la selección.`,
    'm.36': `Un clic copia los datos de soporte. No incluye nada personal.`,
    'news.version': `Versión 1.6.0 · publicada el 22 de diciembre de 2026`,
    'news.h2': `Novedades de la versión 1.6`,
    'news.1': `<strong>Los enlaces de correo y los archivos guardados se abren en Mindy</strong><span>Haz clic en un enlace mailto: y se abre un mensaje nuevo, listo para enviar. Haz doble clic en un archivo .eml guardado para leerlo.</span>`,
    'news.2': `<strong>Ctrl+Z deshace tu último movimiento</strong><span>Deshace un movimiento, archivado, envío a correo no deseado o eliminación. Hasta 10 acciones en esta sesión.</span>`,
    'news.3': `<strong>Mira quién te escribió de verdad</strong><span>Una verificación discreta para remitentes confirmados, una advertencia tranquila cuando no se puede confirmar un remitente, y una alerta para nombres falsos.</span>`,
    'news.4': `<strong>Contador de rastreadores en el lector</strong><span>Cada mensaje muestra cuántos rastreadores detectados se bloquearon. Los rastreadores siguen bloqueados, incluso para remitentes de confianza.</span>`,
    'news.5': `<strong>Cuentas de trabajo y escuela de Microsoft 365</strong><span>Inicia sesión con tu cuenta Microsoft de trabajo o escuela, junto a tus cuentas personales de Outlook.com y Hotmail.</span>`,
    'news.6': `<strong>Eliminación rápida al pasar el cursor</strong><span>Un icono de papelera en cada fila de mensaje. Las eliminaciones definitivas siguen pidiendo confirmación.</span>`,
    'news.more': `Lee las notas de la versión`,
    'themes.h2': `Tu estilo, tus colores`,
    'themes.lede': `El mismo diseño en todos los temas, así la bandeja nunca se siente nueva.`,
    'alt.dark': `Mindy en tema oscuro, con barra lateral y lector oscuros.`,
    'alt.brisa': `Mindy en el tema Brisa: superficies neutras con una selección azul.`,
    'alt.aire': `Mindy en el tema Aire: un fondo gris suave con paneles blancos.`,
    'alt.cristal': `Mindy en el tema Cristal en modo claro, con un fondo azul frío.`,
    'theme.dark': `Oscuro`,
    'priv.h2': `Tu correo se queda entre tú y tu proveedor`,
    'priv.lede': `Mindy se conecta directamente con tu proveedor de correo. Nosotros nunca vemos tu correo.`,
    'priv.1.t': `Sin servidor de Mindy`,
    'priv.1.d': `Mindy se conecta directamente con tu proveedor de correo. No hay cuenta de Mindy ni nube de Mindy.`,
    'priv.2.t': `Sin anuncios ni rastreo`,
    'priv.2.d': `La app no envía datos de uso ni analítica.`,
    'priv.3.t': `No se guarda en disco`,
    'priv.3.d': `Los mensajes completos viven en memoria y desaparecen al cerrar. La lista de carga rápida opcional solo guarda encabezados y vistas previas cortas, cifrados.`,
    'priv.4.t': `Contraseñas en tu llavero`,
    'priv.4.d': `Las contraseñas y los tokens de inicio de sesión van al Administrador de credenciales de Windows, al Llavero de macOS o al llavero de Linux.`,
    'priv.5.t': `Las imágenes remotas siguen apagadas`,
    'priv.5.d': `Las imágenes de internet esperan hasta que las permitas. Los rastreadores detectados nunca se cargan.`,
    'g.h2': `Acerca de Mindy e inicio de sesión con Google`,
    'g.lede': `Esta página explica qué hace Mindy con Gmail y con los datos de usuario de Google. No necesitas una cuenta para leerla.`,
    'g.more': `Los detalles completos están en la <a href="privacy.html">política de privacidad de Mindy</a>.`,
    'g.t1': `Qué es Mindy`,
    'g.d1': `Una aplicación de escritorio llamada Mindy, instalada en tu computadora. No es un servicio web, y ningún servidor de Mindy recibe tu correo.`,
    'g.t2': `Qué hace con Gmail`,
    'g.d2': `En tu computadora, Mindy lee, organiza y envía tus mensajes de Gmail, mediante los protocolos estándar IMAP y SMTP.`,
    'g.t3': `Acceso solicitado`,
    'g.d3': `Cuando eliges Iniciar sesión con Google, Mindy solicita <code>https://mail.google.com/</code>, el alcance que permite el acceso IMAP y SMTP a tu correo. El token de inicio de sesión se guarda en el almacén de credenciales de tu sistema operativo.`,
    'g.t4': `Cómo se usan los datos de usuario de Google`,
    'g.d4': `Solo en tu computadora, para mostrar y administrar tu correo. Los datos de usuario de Google no se transfieren a los desarrolladores de Mindy ni a terceros, y no se usan para publicidad ni para entrenar modelos de IA o de aprendizaje automático.`,
    'g.t5': `Uso limitado`,
    'g.d5': `El uso y la transferencia que hace Mindy de la información recibida de las API de Google cumplen la <a href="https://developers.google.com/terms/api-services-user-data-policy">Política de datos de usuario de los Servicios de API de Google</a>, incluidos los requisitos de Uso limitado.`,
    'g.t6': `Revocar el acceso`,
    'g.d6': `Quita la cuenta en Mindy cuando quieras, o revoca el acceso en la configuración de accesos de terceros de tu cuenta de Google.`,
    'cta.h2': `Listo cuando tú lo estés.`,
    'cta.lede': `Descarga gratis. Funciona en Windows, Mac y Linux.`,
    'foot.label': `Pie de página`,
    'foot.privacy': `Política de privacidad`,
    'foot.guide': `Guía de usuario`,
    'foot.notes': `Notas de la versión`,
    'foot.source': `Código fuente`,
    'foot.text': `Mindy 1.6.0 · Gratis y con licencia MIT.`,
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
    'pp.contact': `Preguntas sobre privacidad: <a href="https://github.com/xmasdv/mindy/issues">abre un issue</a> en GitHub. Problemas de seguridad: sigue <a href="https://github.com/xmasdv/mindy/blob/main/SECURITY.md">SECURITY.md</a>.`,
    'pp.foot': `Mindy — código abierto con licencia MIT.`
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
    textEls.forEach(function (t) { t.el.innerHTML = text(t.key, lang, t.en); });
    attrEls.forEach(function (t) { t.el.setAttribute(t.attr, text(t.key, lang, t.en)); });
    setVersion();
    markButtons(lang);
  }

  function storedLang() {
    try { return localStorage.getItem(STORE_KEY); } catch (e) { return null; }
  }
  function saveLang(lang) {
    try { localStorage.setItem(STORE_KEY, lang); } catch (e) { /* private mode: keep going */ }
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

  function detectOs() {
    var ua = navigator.userAgent || '';
    if (/Android|iPhone|iPad|iPod/i.test(ua)) return 'win';
    var p = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
    if (/Mac/i.test(p) || /Macintosh/.test(ua)) return 'mac';
    if (/Linux|X11/i.test(p) || /Linux|X11/.test(ua)) return 'linux';
    return 'win';
  }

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
    [].forEach.call(document.querySelectorAll('[data-os-note]'), function (el) {
      el.hidden = el.getAttribute('data-os-note') !== os;
    });
    [].forEach.call(document.querySelectorAll('[data-other]'), function (el) {
      el.hidden = el.getAttribute('data-other') === asset;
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
    Object.keys(SUFFIX).forEach(function (key) {
      var suffix = SUFFIX[key];
      var prefix = 'Mindy_' + version + '_';
      var hit = rel.assets.filter(function (a) {
        return a && typeof a.name === 'string' && a.name.indexOf(prefix) === 0 &&
          a.name.slice(-suffix.length) === suffix &&
          typeof a.browser_download_url === 'string' && a.browser_download_url.indexOf(ORIGIN) === 0;
      })[0];
      if (hit) urls[key] = hit.browser_download_url;
    });
    if (Object.keys(urls).length !== Object.keys(SUFFIX).length) return;
    Object.keys(urls).forEach(function (key) {
      [].forEach.call(document.querySelectorAll('a[data-asset="' + key + '"]'), function (a) {
        a.setAttribute('href', urls[key]);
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

  /* Init */
  translate(initialLang());

  [].forEach.call(document.querySelectorAll('.lang [data-lang]'), function (b) {
    b.addEventListener('click', function () {
      var lang = b.getAttribute('data-lang');
      saveLang(lang);
      translate(lang);
    });
  });

  if (document.querySelector('.dl-primary')) {
    showOs(detectOs());
    fetchLatest();
  }
})();
