# French. Written against locales/en-US.ftl, which owns the set of messages and the name and
# kind of every argument.
#
# Glossary, so that one thing is called one thing throughout:
#
#   planner      le planificateur   the model holding the conversation
#   processor    le processeur      an isolated model handed slots and nothing else
#   turn         le tour            one round of work, from a prompt to a reply
#   trusted      fiable             content the planner is allowed to read
#   untrusted    non fiable         content it is not
#   to vouch     approuver          a person saying they have read something
#   workspace    l'espace de travail
#   transcript   la transcription
#   scroller     le défilement      the mode Ctrl-O opens over the transcript
#   token        le jeton
#   hunk         le morceau         a run of changed lines in a file, as `git add -p` calls it
#
# What is deliberately left in English: the names of commands (`/model`, `/add-dir`), of
# environment variables (`$EDITOR`), of release channels, and the letters a question is
# answered with. Those are typed rather than read.


## Compter

count-turns = { $count ->
    [one] { $count } tour
   *[other] { $count } tours
    }


## Le démarrage, et les mots affichés avant qu'une interface existe

cli-tagline =
    bravebot { $version } : un agent polyvalent résistant à l'injection de prompt
cli-usage-heading = Utilisation :
cli-usage-interactive = Démarrer une session interactive
cli-usage-interactive-prompt = Démarrer une session interactive et envoyer l'invite comme premier tour
cli-usage-plain = Session en lignes, rejoint celle d'ici sauf avec --fresh
cli-usage-task = Exécuter une seule tâche
cli-usage-piped = ... avec une entrée redirigée, jamais fiable
cli-usage-resume = Reprendre une session dans ce répertoire
cli-usage-from-pr = Reprendre une session liée à une pull request
cli-usage-continue = Reprendre la session la plus récente de ce répertoire
cli-usage-resume-task = Envoyer une tâche unique comme tour suivant d'une session
cli-usage-continue-task = Envoyer une tâche unique comme tour suivant de la session la plus récente
cli-usage-fork = Dupliquer une session pour explorer une autre voie
cli-usage-doctor = Vérifier la configuration et le confinement
cli-usage-doctor-sandbox = Exécuter les flux de travail courants dans le bac à sable et indiquer lesquels fonctionnent
cli-usage-update = Afficher la commande qui met à jour cette copie
cli-usage-update-apply = Mettre à jour une copie apt ou dnf, après confirmation par sa base de paquets et votre accord
cli-usage-bug-report = Écrire la version, le rapport de doctor et le nom du journal le plus récent dans un fichier à joindre à un rapport de bogue
cli-import-leo-creds-retired = bravebot n'importe plus d'abonnement Leo depuis Brave. Les requêtes premium utilisent une clé enregistrée avec `bravebot auth login brave`
cli-usage-import-providers = Importer un service de modèle configuré par Claude Code ou opencode
cli-usage-auth-login = Se connecter à un service de modèle, en listant chaque façon si aucune n'est nommée
cli-usage-auth-logout = Oublier la clé premium de Brave enregistrée, une clé de passerelle, ou une connexion ChatGPT ou xAI
cli-usage-auth-status = Dire si une connexion est utilisable, avec le code de sortie 0 seulement si elle l'est
cli-usage-mcp = Déclarer, lister et approuver des serveurs MCP
cli-usage-completion = Afficher un script de complétion pour le shell
cli-usage-shell-init = Afficher le hook de shell qui donne à @bravebot les commandes que vous avez lancées
cli-usage-permissions = Indiquer quelle règle de permission décide d'un appel d'outil
permissions-check-usage = permissions check attend une famille et ce sur quoi s'informer : Read <chemin>, Edit <chemin>, Bash <programme> [arguments], WebFetch <hôte ou URL>, WebSearch, ou Mcp <serveur:outil>
permissions-check-decision = décision
permissions-check-deny = refuser
permissions-check-ask = demander
permissions-check-allow = autoriser
permissions-check-none = aucune règle ne correspond, les contrôles ordinaires décident
permissions-check-short-name = refusé, car une règle de commande est en vigueur et un nom court 8.3 ne peut pas lui être comparé
permissions-check-rule = règle
permissions-check-file = fichier
permissions-check-reason = raison
permissions-check-granted = accordée à la question pour cet espace de travail, écrite dans { $path }
permissions-check-not-in-force = sans effet : { $rule } dans { $path } autoriserait cet appel une fois accordée à la question
cli-usage-sessions = Lister les sessions qui continuent après la fermeture du terminal, groupées par état dans un terminal
cli-usage-sessions-stop = En arrêter une
cli-usage-sessions-list = Lister les sessions enregistrées pour ce répertoire
cli-usage-sessions-delete = Supprimer une session enregistrée, son journal d'audit et son index de recherche
cli-usage-sessions-purge = Supprimer toutes les sessions enregistrées pour ce répertoire
cli-usage-sessions-import = Copier les sessions qu'un autre agent a gardées pour ce répertoire
cli-usage-stats = Totaliser les tours et les jetons dépensés par les sessions enregistrées ; accepte --days <n>, --models et --project [<répertoire>] ; ou compare <fichier ou enregistrements> --baseline <id> met côte à côte des exécutions d'essaim enregistrées ; ou confirm <enregistrement> note ce qu'une exécution a atteint
cli-usage-bg = Démarrer une session qui continue après la fermeture du terminal
cli-usage-attach = Rejoindre le terminal d'une session en arrière-plan
cli-usage-reply = Envoyer une invite à une session en arrière-plan inactive

cli-keys-heading = Touches interactives :
cli-key-send = Envoyer
cli-key-audit = Afficher ou masquer le journal d'audit
cli-key-history = Revenir sur les invites envoyées
cli-key-history-search = Rechercher parmi les messages envoyés
cli-key-scroll = Faire défiler la transcription
cli-key-jump = Aller au début ou au plus récent
cli-key-cancel = Annuler un tour en cours, vider la saisie, ou partir
cli-key-leave = Partir

cli-commands-heading = Commandes interactives :
cli-name-a-file = Inclure un fichier de l'espace de travail comme contexte fiable

## Une session en lignes : pas d'écran à elle, pas de couleur, rien de redessiné

cli-plain-opening =
    bravebot { $version } en lignes, { $model }. Une ligne est une demande ; la fin de
    l'entrée (Ctrl-D) termine la session.
# Dit lorsque --plain est donné avec autre chose qu'un terminal sur l'entrée standard. Les lignes
# qu'il lit sont des demandes, et rien ne se porte garant de ce qu'un tube transporte.
cli-plain-needs-a-terminal =
    --plain lit ce que vous tapez, donc son entrée doit être un terminal. Utilisez -p pour
    exécuter une seule tâche avec une entrée redirigée, lue comme un contexte mis en quarantaine.
# Dit lorsque --plain est donné à côté d'une autre manière de démarrer. Il démarre une session
# plutôt qu'il ne la décrit, donc il n'y a rien à combiner avec lui.
cli-plain-takes-nothing-else =
    --plain démarre une session et ne prend aucun autre argument que --fresh, écrit après lui.
    --incognito, --dangerously-skip-permissions, --settings et --agent vont avec lui ; tout le reste
    est une autre manière de démarrer.
plain-joining = La session { $id } est déjà en cours dans ce répertoire, ce terminal la rejoint donc. Pour démarrer plutôt une nouvelle session : bravebot --plain --fresh
plain-several-running = Plusieurs sessions sont en cours dans ce répertoire : { $ids }. Rejoignez-en une avec bravebot attach <id>, ou démarrez-en une nouvelle avec bravebot --plain --fresh.
plain-running-not-joined = La session { $id } est en cours dans ce répertoire, et la rejoindre n'appliquerait pas { $flag }, une nouvelle session démarre donc. Pour rejoindre celle en cours, retirez { $flag }.
# Dit lorsque la question de démarrage n'est pas posée parce qu'une session antérieure ici a reçu
# l'ordre de retenir la réponse (TRUST-23). Une session en lignes n'a pas de commandes à barre
# oblique, donc les moyens de se faire reposer la question sont ceux qu'elle peut nommer.
# Dit sur stderr par une exécution unique qui s'ouvre avec une réponse retenue sur son répertoire de
# travail ou sur la racine de l'arbre git qui l'entoure, et qui nomme le répertoire concerné.
cli-trusting-kept =
    { $directory } approuvé (vous l'avez approuvé { $when } ; pour que la question
    soit reposée, lancez /forget-trust dans bravebot, ou supprimez de { $path } les lignes qui le
    nomment)

cli-plain-trusting-kept =
    { $directory } approuvé (vous l'avez approuvé { $when } ; pour que la question
    soit reposée, lancez /forget-trust dans bravebot sans --plain, ou supprimez de { $path } les
    lignes qui le nomment)
cli-plain-trusting-kept-root =
    { $directory } approuvé, dans { $root } (vous avez approuvé { $root } { $when } ; pour que la
    question soit reposée, lancez /forget-trust dans bravebot sans --plain, ou supprimez de { $path } les
    lignes qui nomment { $root })
cli-plain-trust-kept =
    { $directory } approuvé, et les sessions démarrées ici plus tard ne demanderont plus ; pour
    revenir dessus, lancez /forget-trust dans bravebot sans --plain, ou supprimez de { $path } les
    lignes qui le nomment
cli-plain-trust-remember-where =
    Pour revenir dessus, lancez /forget-trust dans bravebot sans --plain, ou supprimez de ce
    fichier les lignes qui nomment ce répertoire :
local-host-trust-remember-where =
    Pour revenir dessus, lancez /forget-trust dans bravebot dans ce répertoire, ou supprimez de ce
    fichier les lignes qui nomment ce répertoire :
# Dit quand une session en arrière-plan est relancée et que sa conversation précédente a été relue
# depuis son enregistrement (BG-1).
cli-plain-resumed = Reprise de la conversation précédente de cette session ({ $count }).

mode-ask = ◇ demande avant d'agir
mode-accept-edits = ⏵ modifications acceptées
mode-plan = ⏸ mode plan
mode-bypass = ⏵⏵ permissions contournées
mode-auto = ⏵⏵ mode automatique
mode-accept-runs = ⏵⏵ modifications et exécutions acceptées

cli-options-heading = Options :
cli-option-file = Inclure un fichier de l'espace de travail comme contexte (répétable)
cli-option-session-ref = Ajouter la partie la plus récente d'une session antérieure de ce répertoire à la tâche (répétable)
cli-option-add-dir = Accéder à un répertoire hors de celui de travail (répétable)
cli-option-trust-workspace = Approuver le répertoire de travail pour cette exécution, comme le fait un oui à la question du démarrage
cli-option-settings = Lire ce fichier de réglages pour cette exécution, au-dessus de ceux trouvés sur le disque
cli-option-run-network =
    Si les programmes lancés par `run` peuvent joindre le réseau. closed le refuse à tous sauf à la
    récupération d'un gestionnaire de paquets, à git ou gh avec une opération distante, à curl, à ssh et
    à une étape avec une portée distante
cli-option-sandbox-allow-read =
    Laisser les programmes lancés par `run` lire ce chemin ou ce motif, ce qui lève un refus qui le vise. Réglage : sandbox.filesystem.allowRead (répétable)
cli-option-sandbox-deny-read =
    Refuser aux programmes lancés par `run` la lecture de ce chemin ou de ce motif. Réglage : sandbox.filesystem.denyRead (répétable)
cli-option-sandbox-allow-write =
    Laisser les programmes lancés par `run` écrire ce chemin, qu'ils peuvent aussi lire. Réglage : sandbox.filesystem.allowWrite (répétable)
cli-option-sandbox-deny-write =
    Refuser aux programmes lancés par `run` l'écriture de ce chemin, un dossier de la session compris. Réglage : sandbox.filesystem.denyWrite (répétable)
cli-option-log-level =
    Ce qui est écrit de la forme d'un échec dans le journal de diagnostic : error (par défaut), info ou debug.
    Hôtes, statuts et décomptes seulement, jamais de contenu ; une session incognito n'écrit rien
cli-option-agent = Adresser chaque tour à cette définition, comme /agent le fait pour un seul
cli-option-agents = Des définitions pour cette seule exécution, en objet JSON de nom vers définition, ou un fichier qui en contient un
cli-option-issue = Donner à la session ouverte ce lien d'issue, comme /issue
cli-option-pr = Donner à la session ouverte ce lien de pull request, comme /pr
cli-option-system-prompt =
    Remplacer la phrase d'ouverture de l'invite système du planificateur à chaque tour. Le reste demeure
cli-option-append-system-prompt =
    Ajouter ce texte aux instructions permanentes du planificateur à chaque tour, après AGENTS.md
cli-option-mode = turn (par défaut) décide étape par étape ; manifest planifie tout le déroulement d'abord
cli-option-model = Le modèle demandé par cette exécution, à la place de celui mémorisé ou configuré
cli-option-advisor = Un modèle auquel l'agent peut poser une question, proposé comme l'outil advisor
cli-option-processor-model = Le modèle sur lequel tournent les processeurs, à la place du réglage processorModel. inherit les fait tourner sur le modèle de cette exécution
cli-option-tools = Ne proposer à l'agent que ces outils, séparés par des virgules. Il ne peut pas en ajouter un qu'un réglage a retiré
cli-option-no-shell = Ne proposer à l'agent aucun outil qui lance un programme ou lit ce qu'il a affiché
cli-option-effort = L'effort de réflexion demandé par cette exécution, à la place de celui mémorisé ou configuré
cli-option-print = Non interactif. Lit l'entrée redirigée comme contexte en quarantaine
cli-option-interactive = Ouvrir la session interactive et envoyer cette invite comme premier tour ; --model et --effort peuvent aller avant -i ou après l'invite
cli-option-trace = Afficher le journal d'audit
cli-option-json = Afficher un objet de résultat sur stdout au lieu de la réponse
cli-option-json-stream = Afficher un événement par ligne sur stdout pendant l'exécution, puis l'objet de résultat
cli-option-input-format = Lire des tours sur stdin en lignes JSON avec lines (implique --json-stream)
cli-option-trust-input-lines = Tenir les lignes de stdin pour vos propres mots et non ceux d'un programme (demande --input-format lines)
cli-option-approve-input-lines = Laisser le programme qui envoie les lignes approuver ou refuser chaque écriture, exécution ou récupération une fois l'appel montré (demande --input-format lines)
cli-option-output-schema = Exiger que la réponse respecte le schéma JSON de ce fichier ; avec --json, la valeur est dans « structured »
cli-option-output-repair = Avec --output-schema, 1 permet une requête sans outils pour réécrire une réponse qui ne le respecte pas (0 par défaut)
cli-option-answer-shape = Donner à la définition de délégué appelée nom la forme de réponse du fichier au chemin donné : elle répond une fois, sans outils, et seul ce qui respecte la forme parvient au planificateur
cli-option-organization = Limiter cette exécution à l'organisation de ce nom dans le réglage organizations : seuls ses délégués peuvent être lancés, et l'exécution est enregistrée pour stats compare
cli-option-goal = Travailler vers cette condition : après chaque tour, un juge dit si elle est remplie, et le travail est renvoyé jusqu'à ce qu'elle le soit ; termine avec le statut 7 si elle ne l'est jamais
cli-option-max-rounds = Arrêter l'exécution quand l'agent demande plus de cycles d'appels d'outils que ce nombre, avec le statut 8
cli-option-max-tokens = Arrêter l'exécution avant une requête une fois ce nombre de jetons dépensé, avec le statut 8 ; une exécution dont la requête suivante dépasserait ce nombre répond à sa dernière requête sans outils, aussi avec le statut 8
cli-option-max-seconds = Arrêter l'exécution avant une requête une fois ce nombre de secondes écoulé, avec le statut 8 ; avec 30 secondes ou moins restantes, aucun délégué n'est démarré
cli-option-idempotency-key = Exécuter une tâche une seule fois pour cette clé : la même commande relancée attend son résultat et le reçoit, et une autre commande sous la même clé se termine avec le statut 9
cli-option-incognito = Ne rien écrire dans ~/.bravebot : ni historique, ni session, ni préférence
cli-option-safe =
    Ne charger ni hooks, ni skills, ni définitions, ni serveurs MCP, ni AGENTS.md. La connexion, le modèle et les permissions s'appliquent toujours
cli-option-locked =
    Comme --safe, et ne lire aucun fichier de réglages du projet ou local, et refuser --dangerously-skip-permissions
cli-locked-refuses-bypass =
    { $flag } est refusé avec --locked : une exécution verrouillée n'ouvre jamais le mode bypass
cli-accept-edits-not-with-bypass =
    --accept-edits est refusé avec { $flag } : le second répond à toutes les questions du premier et à d'autres, précisez donc lequel vous voulez
cli-accept-edits-needs-a-run =
    --accept-edits s'applique à une exécution ponctuelle, comme -p "tâche". Une session a la touche de mode
cli-auto-not-with-bypass =
    --auto est refusé avec { $flag } : le second répond à toutes les questions du premier et à d'autres, précisez donc lequel vous voulez
cli-auto-not-with-accept-edits =
    --auto est refusé avec --accept-edits : auto répond aussi à une écriture comme le fait l'acceptation des modifications, donnez donc --auto seul
cli-auto-needs-a-run =
    --auto s'applique à une exécution ponctuelle, comme -p "tâche", ou à une session qui s'ouvre dans le terminal. Cette ligne ne démarre ni l'une ni l'autre
cli-option-vet =
    Pour cette exécution, laisser une vérification répondre : le contenu où elle ne trouve rien est
    promu sans vous demander, et quand personne ne peut être consulté, tout le reste est retenu
cli-option-sandbox =
    Jusqu'où peuvent aller les programmes que `run` lance : strict, read-only, workspace-write ou off. Un fichier géré peut fixer un plancher que cette option ne peut pas franchir
cli-option-dangerously-skip-permissions =
    Contourner toutes les vérifications de permission. Recommandé uniquement pour des bacs à sable
    sans accès à Internet
cli-option-dangerously-bypass-approvals-and-sandbox =
    Contourner toutes les vérifications de permission et ne confiner aucun programme, comme
    --dangerously-skip-permissions avec --sandbox off. Recommandé uniquement pour des machines que vous pouvez perdre
cli-bypass-and-sandbox-disagree =
    --dangerously-bypass-approvals-and-sandbox désactive le bac à sable, et --sandbox { $mode } le demande actif. Donnez l'un des deux
cli-option-accept-edits =
    Pour une exécution ponctuelle, écrire les fichiers sans demander. Les commandes, les
    récupérations et une écriture qui créerait un identifiant restent refusées
cli-option-auto =
    Laisser un classificateur répondre pour une commande que le bac à sable confine et pour la
    première récupération d'une URL, et écrire les fichiers sans demander. Dans une exécution
    ponctuelle, tout ce que le classificateur n'autorise pas est refusé, de même qu'une écriture qui
    créerait un identifiant. Une session s'ouvre dans ce mode et vous pose ces questions. La touche de
    mode le quitte, et permissions.startInAuto dans ~/.bravebot/settings.json ouvre les sessions dans
    ce mode sans l'option
cli-option-help = Afficher ce message
cli-option-version = Afficher la version


## Ce qu'une exécution en ligne de commande dit quand elle ne peut pas démarrer

cli-unknown-option = option inconnue : { $flag }
cli-completion-needs-a-shell = completion attend l'un de bash, zsh ou fish
cli-shell-init-needs-a-shell = shell-init attend l'un de bash, zsh ou fish
cli-bug-report-takes-nothing-else = bug-report n'accepte aucun argument
cli-update-takes-nothing-else = update n'accepte aucun argument hormis --apply
bug-report-no-state-directory = bug-report n'écrit rien dans une session incognito ou sans répertoire personnel
bug-report-not-written = le rapport de bogue n'a pas été écrit : { $problem }
cli-file-needs-a-path = --file demande un chemin
cli-session-ref-needs-an-id = --session-ref demande un identifiant de session
cli-resume-needs-an-id = --resume demande l'identifiant d'une session lorsqu'il accompagne une tâche
# Le drapeau est --resume ou --continue, tel qu'il a été tapé.
cli-resume-not-with-a-manifest =
    { $flag } ne va pas avec --mode manifest : une exécution planifiée n'a aucune conversation à poursuivre
cli-add-dir-needs-a-path = --add-dir demande le chemin absolu d'un répertoire
cli-directory-ends-checkouts = { $directory } contient le répertoire de travail, donc aucun délégué n'obtient de copie de travail tant qu'il est ouvert ; relancez sans --add-dir { $directory } pour en avoir une
cli-settings-needs-a-path = --settings demande le chemin d'un fichier de réglages
cli-settings-not-a-file = --settings ne nomme aucun fichier : { $path }
cli-run-network-needs-a-word = --run-network demande open ou closed
cli-run-network-unknown = --run-network accepte open ou closed, pas { $word }
cli-sandbox-flag-needs-a-path = { $flag } demande un chemin
cli-log-level-needs-a-word = --log-level demande error, info ou debug
cli-log-level-unknown = --log-level accepte error, info ou debug, pas { $word }
cli-tools-needs-a-list = --tools demande une liste de noms d'outils séparés par des virgules
cli-tools-unknown = --tools nomme { $name }, qui n'est pas un outil. Les outils sont : { $known }
cli-tools-not-for-a-command =
    --tools et --no-shell limitent les outils proposés à une session ou à une tâche, et { $command } ne démarre ni l'une ni l'autre
cli-tools-not-with-a-manifest =
    --tools et --no-shell ne vont pas avec --mode manifest : les étapes d'une exécution planifiée sont prévues puis exécutées d'après le plan, et non choisies dans une liste d'outils
cli-agent-needs-a-name = --agent demande le nom d'une définition
cli-agent-not-for-a-command =
    --agent nomme la définition sous laquelle travaille une session ou une tâche, et { $command }
    ne démarre ni l'une ni l'autre
cli-agent-not-with-a-manifest =
    --agent ne va pas avec --mode manifest : une exécution planifiée prévoit chaque étape avant
    qu'aucune ne s'exécute, et une définition est désignée un tour à la fois
cli-agents-needs-a-value = --agents demande un objet JSON de définitions, ou le chemin d'un fichier qui en contient un
cli-agents-not-for-a-command =
    --agents donne des définitions à une session ou à une tâche, et { $command }
    ne démarre ni l'une ni l'autre
cli-agents-not-with-a-manifest =
    --agents ne va pas avec --mode manifest : une exécution planifiée prévoit chaque étape avant
    qu'aucune ne s'exécute, et elle ne désigne ni ne délègue à aucune définition
cli-agents-unreadable = --agents { $path } n'a pas pu être lu : { $problem }
cli-agents-not-a-file = --agents { $path } n'est pas un fichier
cli-agents-file-writable = --agents { $path } est dans un répertoire qu'une commande peut écrire, et cette plateforme ne peut pas en protéger ce seul fichier ; nommez un fichier hors du répertoire de travail et des répertoires ajoutés, ou donnez les définitions sur la ligne de commande
agents-given-not-json = --agents n'est pas du JSON : { $problem }
agents-given-not-an-object = --agents prend un objet JSON de nom vers définition
agents-given-no-name = --agents a une entrée au nom vide, ou commençant ou finissant par une espace, ou contenant un saut de ligne
agents-given-entry-not-an-object = { $definition } a été refusée : ce n'est pas un objet JSON
agents-given-value = { $definition } a été refusée : { $key } ne prend pas une valeur de ce type JSON
agents-given-name-key = { $definition } a été refusée : le nom d'une entrée est sa clé, elle ne prend donc pas de clé name
agents-given-needs-a-path = { $definition } a été refusée : { $key } demande un fichier sur disque, qu'une entrée de --agents n'a pas
# Le drapeau est --system-prompt ou --append-system-prompt, tel qu'il a été tapé.
cli-system-prompt-needs-text = { $flag } demande le texte à utiliser
cli-system-prompt-not-for-a-command =
    { $flag } donne des mots à une session ou à une tâche, et { $command } ne démarre ni l'une ni l'autre
cli-system-prompt-not-with-a-manifest =
    { $flag } ne va pas avec --mode manifest : le planificateur d'une exécution planifiée ne le lit pas
cli-agent-no-such-definition = aucune définition ne s'appelle { $name } ; cette exécution a résolu { $names }
cli-agent-no-such-definition-unread =
    { $count ->
        [one] aucune définition ne s'appelle { $name } ; cette exécution a résolu { $names }. 1 définition dans .bravebot/agents n'a pas été lue : -p ne pose aucune question de confiance, donc il ne lit que ~/.bravebot/agents
       *[other] aucune définition ne s'appelle { $name } ; cette exécution a résolu { $names }. { $count } définitions dans .bravebot/agents n'ont pas été lues : -p ne pose aucune question de confiance, donc il ne lit que ~/.bravebot/agents
    }
cli-plain-working-under = chaque demande est adressée à { $definition }
cli-agent-setting-gone =
    le réglage agent désigne { $definition }, qui n'a pas été résolue : poursuite sans définition
cli-plain-working-under-model = chaque demande est adressée à { $definition }, qui demande { $model }
cli-bypass-unreachable =
    { $flag } est refusé : permissions.bypassUnreachable dans { $path } rend
    ce mode inaccessible ici. Retirez-le de ce fichier, ou lancez sans l'option.
cli-sandbox-needs-a-mode = --sandbox demande l'un de : { $names }
cli-sandbox-refused-flag =
    --sandbox { $asked } est refusé : { $pinned_in } fixe sandbox.mode à { $pinned }, et une exécution ne peut
    lire ni écrire davantage. { $looser } Lancez avec --sandbox { $pinned }, ou sans l'option.
cli-sandbox-refused-file =
    sandbox.mode { $asked } dans { $asked_in } est refusé : { $pinned_in } fixe sandbox.mode à { $pinned },
    et une exécution ne peut lire ni écrire davantage. { $looser } Remplacez-le par { $pinned } là,
    ou retirez-le.
sandbox-looser-reads = { $asked } lit davantage de la machine que { $pinned }.
sandbox-looser-writes = { $asked } écrit davantage que { $pinned }.
sandbox-looser-both = { $asked } lit davantage de la machine et écrit davantage que { $pinned }.
cli-sandbox-refused-network-flag =
    --sandbox { $asked } est refusé : { $pinned_in } fixe run.network à closed, et un programme lancé
    sans bac à sable n'est pas tenu à cela. Lancez avec --sandbox workspace-write ou plus strict, ou sans l'option.
cli-sandbox-refused-network-file =
    sandbox.mode { $asked } dans { $asked_in } est refusé : { $pinned_in } fixe run.network à closed, et
    un programme lancé sans bac à sable n'est pas tenu à cela. Modifiez-le là, ou retirez-le.
cli-mode-needs-a-name = --mode demande l'un de : { $names }
cli-model-needs-a-name = --model demande le nom d'un modèle
cli-goal-needs-a-condition = --goal demande la condition vers laquelle travailler
cli-goal-not-with-a-manifest = --goal est incompatible avec --mode manifest, qui exécute son plan une fois et n'a aucune conversation où renvoyer le travail
cli-goal-impossible = l'objectif ne peut pas être atteint : { $reason }
cli-goal-unreadable = la vérification n'a pas répondu par un verdict : il n'y a donc rien sur quoi agir et l'exécution s'arrête
cli-goal-quarantined =
    cette conversation a rencontré du contenu non fiable ; un verdict à son sujet n'est donc pas
    quelque chose sur quoi ce programme a le droit d'agir, et l'exécution s'arrête
cli-goal-stalled =
    l'objectif a renvoyé le travail sans qu'un tour fasse d'appel d'outil, et a cessé de le renvoyer
cli-goal-failed = l'objectif n'a pas pu être vérifié : { $problem }
cli-output-schema-needs-a-path = --output-schema demande le chemin d'un fichier de schéma JSON
cli-output-repair-needs-a-count = --output-repair demande 0 ou 1
cli-output-repair-needs-a-schema = --output-repair demande --output-schema, qui dit ce qu'une réponse doit respecter
cli-answer-shape-needs-a-value = --answer-shape demande le nom d'une définition et le chemin d'un fichier de forme, sous la forme nom=chemin
cli-answer-shape-unreadable = --answer-shape n'a pas pu lire { $path } : { $problem }
cli-answer-shape-not-a-shape = { $path } n'est pas une forme de réponse : ce doit être un objet JSON de champs, chacun une énumération, un nombre ou un entier dans un intervalle, un booléen, un identifiant, ou une courte liste de ceux-ci
cli-organization-needs-a-name = --organization demande le nom d'une organisation du réglage organizations
cli-organization-unknown = --organization nomme { $name }, que le réglage organizations ne définit pas
cli-organization-name-unrecordable = --organization nomme une organisation qu'un enregistrement ne peut pas contenir : un nom compte au plus { $most } caractères, sans caractère de contrôle ni caractère invisible
cli-organization-unusable = --organization nomme { $name }, dont l'entrée dans le réglage organizations n'est pas une liste de noms de délégués sous agents, sans maxRunning ou avec une valeur supérieure à zéro
cli-organization-not-with = --organization ne peut pas être utilisé avec { $flag }
cli-organization-not-under-a-definition = --organization ne peut pas être utilisé dans une exécution qui travaille sous la définition { $name }, nommée par --agent, le réglage agent ou la session qu'elle poursuit
cli-organization-not-with-a-manifest = --organization ne peut pas être utilisé avec --mode manifest, qui ne s'exécute pas comme un tour qui lance des délégués
cli-input-format-unknown = --input-format accepte lines
cli-trust-input-lines-needs-lines = --trust-input-lines demande --input-format lines
cli-approve-input-lines-needs-lines = --approve-input-lines demande --input-format lines
cli-approve-input-lines-not-with = --approve-input-lines est incompatible avec { $flag } : { $flag } répond déjà aux questions auxquelles le programme répondrait, et une ligne de commande qui donne les deux ne dit pas laquelle était voulue
cli-input-lines-not-with-a-manifest = --input-format lines ne va pas avec --mode manifest : une exécution planifiée a une seule tâche et aucun tour à ajouter
cli-input-lines-no-prompt = aucune ligne prompt n'est arrivée avant la fin de l'entrée
cli-input-lines-session-lost = la session que cette exécution poursuit n'est plus lisible, donc le tour n'a pas été exécuté : { $problem }
cli-input-lines-session-unsaved = le tour précédent n'a écrit aucun enregistrement de session, donc il n'y a rien à poursuivre et le tour n'a pas été exécuté
cli-output-schema-not-with-a-manifest = --output-schema est incompatible avec --mode manifest, qui donne une réponse par étape et aucune pour l'exécution
cli-answer-shape-not-with-a-manifest = --answer-shape est incompatible avec --mode manifest, qui ne reçoit aucune définition de délégué dont tenir la réponse à une forme
cli-max-rounds-needs-a-count = --max-rounds demande un nombre entier de 1 à { $most }
cli-max-tokens-needs-a-count = --max-tokens demande un nombre entier de jetons, 1 ou plus
cli-max-seconds-needs-a-count = --max-seconds demande un nombre entier de secondes, 1 ou plus
cli-idempotency-key-needs-a-value = --idempotency-key demande une clé
cli-idempotency-key-needs-a-run = --idempotency-key sert à une exécution unique, comme -p "tâche"
cli-idempotency-key-not-while-incognito = --idempotency-key n'est pas disponible avec --incognito, qui ne garde aucun enregistrement pour répondre à une nouvelle tentative
cli-idempotency-key-not-with-piped-input = --idempotency-key n'est pas disponible avec une entrée redirigée, car une nouvelle tentative est reconnue à la seule ligne de commande
cli-idempotency-key-no-state = --idempotency-key a besoin d'un répertoire personnel pour y garder son enregistrement, et il n'y en a pas
cli-idempotency-key-record-problem = rien n'a été exécuté, car l'enregistrement de cette clé d'idempotence est inutilisable : { $problem }
cli-idempotency-key-conflict = cette clé d'idempotence a déjà servi pour une autre commande ou dans un autre répertoire, donc rien n'a été exécuté ; prenez une nouvelle clé pour une nouvelle demande
cli-idempotency-key-waiting = en attente de l'exécution qui détient cette clé d'idempotence
cli-idempotency-key-replayed = rien n'a été exécuté : voici le résultat d'une exécution précédente avec cette clé d'idempotence
cli-idempotency-key-taken-over = une exécution précédente avec cette clé d'idempotence s'est terminée sans résultat, donc la demande est exécutée de nouveau ; ce que cette exécution a déjà modifié le reste
cli-idempotency-key-not-kept = le résultat n'a pas pu être gardé sous cette clé d'idempotence, donc une nouvelle tentative exécutera de nouveau la demande : { $problem }
cli-limit-not-with-a-manifest = { $flag } est incompatible avec --mode manifest, qui planifie tout le déroulement d'abord et ne fait aucun cycle d'appels d'outils
cli-limit-not-with-a-goal = { $flag } est incompatible avec --goal, qui renvoie le travail pour des tours supplémentaires et compterait la limite à nouveau dans chacun
cli-output-schema-not-served = --output-schema est incompatible avec { $model }, auquel on ne peut pas demander une réponse conforme à un schéma
cli-output-schema-unreadable = impossible de lire le schéma de sortie { $path } : { $problem }
cli-output-schema-not-json = le schéma de sortie { $path } n'est pas du JSON
cli-output-schema-not-an-object = dans le schéma de sortie { $path }, { $at } n'est pas un objet JSON
cli-output-schema-unsupported = le schéma de sortie { $path } utilise { $keyword } à { $at }, ce qui n'est pas pris en charge
cli-output-schema-malformed = le schéma de sortie { $path } donne à { $keyword } à { $at } une valeur qu'il ne peut pas prendre
cli-output-schema-mismatch = la réponse ne respecte pas le schéma de sortie à { $at } : { $problem }
cli-output-schema-rule-not-json = la réponse n'est pas une valeur JSON unique
cli-output-schema-rule-type = la valeur est d'un autre type
cli-output-schema-rule-enum = la valeur n'est pas l'une de celles listées
cli-output-schema-rule-const = la valeur n'est pas celle qui est permise
cli-output-schema-rule-required = une propriété obligatoire est absente
cli-output-schema-rule-extra = une propriété que le schéma ne liste pas est présente
cli-output-schema-rule-length = la chaîne est plus courte ou plus longue que permis
cli-output-schema-rule-count = le tableau a moins ou plus d'éléments que permis
cli-output-schema-rule-range = le nombre est inférieur ou supérieur à ce qui est permis
cli-advisor-needs-a-name = --advisor exige le nom d'un modèle
cli-processor-model-needs-a-name = --processor-model exige le nom d'un modèle
cli-advisor-not-with-a-manifest = --advisor est incompatible avec --mode manifest, qui exécute son plan sans planificateur à interroger
cli-effort-needs-a-level = --effort demande l'un de : { $levels }
cli-unexpected-argument = argument inattendu : { $argument }
cli-task-required = une tâche est requise
cli-configuration-problem = erreur de configuration : { $problem }
cli-workspace-problem = erreur d'espace de travail : { $problem }
cli-interface-problem = erreur d'interface : { $problem }
cli-directory-unknown = impossible de savoir de quel répertoire il s'agit
cli-no-such-session = aucune session { $id } dans ce répertoire
cli-manifest-run = { $id } est une exécution planifiée : il n'y a rien à poursuivre, voici ce qu'elle a fait
cli-nothing-to-continue = aucune session à reprendre dans ce répertoire
cli-issue-needs-a-link = --issue nécessite une adresse http ou https
cli-pr-needs-a-link = --pr nécessite une adresse http ou https
cli-links-need-a-session =
    --issue et --pr donnent leurs liens à la session qu'ils ouvrent, et cette ligne de commande n'ouvre aucune session interactive
cli-from-pr-needs-a-value = --from-pr nécessite un numéro ou une adresse de pull request
cli-interactive-needs-a-prompt = -i prend l'invite à envoyer comme premier tour de la session
# Dit quand autre chose que --model ou --effort suit l'invite de -i. La session ouverte prend les
# options que toute façon de démarrer prend, déjà retirées de la ligne à ce stade ; ce qui reste
# décrit une exécution unique.
cli-interactive-takes-nothing-else =
    -i prend une seule invite, entre guillemets si elle contient des espaces, et --model et --effort,
    donc '{ $argument }' est refusé. --file et les autres options d'une tâche vont avec une exécution
    unique (-p).
# Dit quand -i est venu après une tâche au lieu de la précéder.
cli-interactive-not-with-a-task =
    -i ouvre une session, il ne suit donc pas une tâche. --model et --effort vont avant -i ou après son
    invite. --file et les autres options d'une tâche vont avec une exécution unique (-p).
# Dit quand une option propre à une tâche est venue avant -i. $flag est la première de ces options.
cli-interactive-not-after =
    { $flag } est venu avant -i et va avec une exécution unique (-p). Seuls --model et --effort vont
    avec -i, avant lui ou après son invite.
# Dit quand -i est venu après une autre façon de démarrer une session, comme --resume ou --fork.
cli-interactive-not-with-another-start = -i ouvre une nouvelle session, il ne va donc pas avec { $flag }.
# Dit quand -i a reçu autre chose qu'un terminal sur stdin ou stdout, là où rien ne peut afficher
# la session et où personne ne regarde la tâche.
cli-interactive-needs-a-terminal =
    -i ouvre une session sur ce terminal, donc son entrée et sa sortie doivent être celles d'un même
    terminal. Utilisez -p pour exécuter la tâche sans personne pour la regarder.
cli-fork-needs-a-name = --fork nécessite un identifiant de session
cli-piped-input-unreadable = avertissement : impossible de lire l'entrée redirigée : { $problem }
cli-piped-input-too-large =
    l'entrée redirigée dépasse { $limit } Mio. Écrivez-la dans un fichier et nommez celui-ci
    à la place


## Ce qu'une exécution dit quand aucun service de modèle n'est configuré

onboarding-no-model = aucun service de modèle n'est encore configuré
onboarding-import-one =
    { $source } configure un service de modèle que bravebot peut utiliser : lancez `bravebot auth login import` dans un terminal pour l'importer.
onboarding-import-running =
    { $source } tourne ici avec des modèles que bravebot peut utiliser : lancez `bravebot auth login import` dans un terminal pour l'importer.
onboarding-import-keys =
    Une clé d'API pour un service de modèle que bravebot peut utiliser est exportée ici : lancez `bravebot auth login import` dans un terminal pour l'importer.
onboarding-import-both =
    { $first } et { $second } ont chacun un service de modèle que bravebot peut utiliser : lancez `bravebot auth login import` dans un terminal pour les importer.
onboarding-import-three =
    { $first }, { $second } et { $third } ont chacun un service de modèle que bravebot peut utiliser : lancez `bravebot auth login import` dans un terminal pour les importer.
onboarding-import-many =
    { $sources } ont chacun un service de modèle que bravebot peut utiliser : lancez `bravebot auth login import` dans un terminal pour les importer.
onboarding-name-a-configured-model =
    Un service est configuré, mais le modèle en vigueur est l'un de ceux de Brave : indiquez l'un des vôtres avec la clé `model` dans ~/.bravebot/settings.json, ou avec --model pour une exécution unique. `bravebot doctor` indique ce que propose chaque service configuré.
onboarding-chatgpt-signed-in = Une connexion ChatGPT est enregistrée, mais le modèle en vigueur est l'un de ceux de Brave.
onboarding-xai-signed-in = Une connexion xAI est enregistrée, mais le modèle en vigueur est l'un de ceux de Brave.
onboarding-accounts-signed-in = Une connexion ChatGPT et une connexion xAI sont enregistrées, mais le modèle en vigueur est l'un de ceux de Brave.
onboarding-pick-one = Configurez l'une de ces options, puis relancez bravebot :
onboarding-bedrock =
    AWS Bedrock, via votre propre compte : ajoutez un bloc `provider` nommé `amazon-bedrock` dans ~/.bravebot/settings.json, avec sa région et les modèles à proposer.
onboarding-openrouter =
    OpenRouter, ou toute autre passerelle compatible OpenAI : ajoutez un bloc `provider` à son nom dans ~/.bravebot/settings.json, avec la variable qui contient sa clé d'API et les modèles à proposer.
onboarding-chatgpt =
    Un compte ChatGPT Plus ou Pro, si vous en avez un : lancez `bravebot auth login chatgpt` dans un terminal et connectez-vous dans le navigateur qu'il ouvre. Ses modèles sont ensuite proposés dans /model sous la forme chatgpt/<modèle>.
onboarding-xai =
    Un abonnement xAI SuperGrok, si vous en avez un : lancez `bravebot auth login xai` dans un terminal et ouvrez l'adresse qu'il affiche sur n'importe quel appareil. Ses modèles sont ensuite proposés dans /model sous la forme xai/<modèle>.
onboarding-premium =
    Le service premium de Brave, si vous avez une clé : lancez `bravebot auth login brave` dans un terminal et saisissez la clé. Sa passerelle d'IA est encore en développement, donc préférez l'une des quatre ci-dessus pour l'instant.
onboarding-where-to-read =
    Des exemples concrets se trouvent dans https://github.com/brave/bravebot/blob/main/docs/getting-started.md#choosing-a-model-service


## Ce qu'une exécution unique dit à côté de la réponse

cli-notice = note : { $notice }
cli-model-used = modèle : { $model }
cli-something-was-refused =
    note : un contrôle de la politique a refusé quelque chose pendant ce tour
cli-resume-heading = Reprenez cette session avec :
# Quand /cd a déplacé la session, le shell où ceci s'affiche n'est pas là où se trouve
# l'enregistrement, et --resume cherche un identifiant sous le répertoire où il est lancé.
cli-resume-moved = Cette session s'est déplacée vers { $directory }. Reprenez-la depuis là avec :
# Après la ligne, une pour chaque entrée --sandbox-* que la ligne ne reprend pas. Une entrée relative
# se lit depuis le répertoire où la session a commencé, et lorsqu'un nom de ce répertoire contient
# un * ou un ?, le même chemin écrit en entier lit ce caractère comme un joker, ce qu'aucune écriture
# ne peut empêcher.
cli-resume-entry-not-carried = Non reprise : { $flag } { $value }, car le répertoire où cette session a commencé contient un * ou un ? dans son nom, et aucune écriture de l'entrée ne désigne le même endroit depuis un autre répertoire.
cli-resume-agents-not-carried = Non reprise : --agents { $value }, car le nom du répertoire où cette session a commencé n'est pas du texte, et le chemin complet du fichier ne peut donc pas être écrit ici.
cli-resume-settings-not-carried = Non reprise : --settings { $value }, car le nom du répertoire où cette session a commencé n'est pas du texte, et le chemin complet du fichier ne peut donc pas être écrit ici.


## L'état de la configuration et du confinement
#
# Ces noms sont posés dans une colonne de dix caractères : au-delà, la valeur qu'ils nomment
# ne s'aligne plus sur les autres.

doctor-configuration-ok = configuration OK
doctor-endpoint = adresse
doctor-premium = premium
doctor-premium-absent = non configuré
doctor-premium-keyed = { $url }, avec une clé premium
doctor-premium-unkeyed = { $url }, sans clé premium, donc les requêtes vont au point d'accès ci-dessus
doctor-key-id = id de clé
doctor-model = modèle
doctor-model-chosen = { $model } (choisi avec /model)
doctor-model-default = { $model } (par défaut)
doctor-model-set-aside = { $model } (par défaut, car { $pick }, choisi avec /model, n'est servi par aucun service configuré)
doctor-model-refused = { $model } (par défaut, car { $pick }, choisi avec /model, n'est pas demandé sur cette machine)
doctor-key-name = clé
doctor-key = { $key } (jamais transmise)
doctor-ends = fin
doctor-ends-signing-key =
    la clé de signature : émise par le service Brave, qui dérive sa copie d'une graine maîtresse et de cet id de clé ; elle ne prend fin qu'en retirant cet id là-bas et en publiant une autre version, car la clé d'une version est celle de toutes les installations
doctor-ends-aws-access-key =
    une clé d'accès permanente : émise par AWS IAM à l'utilisateur nommé par le profil ; supprimée avec `aws iam delete-access-key`
doctor-ends-aws-session =
    une identification de session : émise par AWS STS pour le profil, et ce programme en demande une autre à l'AWS CLI à chaque requête qu'il construit, de sorte que l'expiration met fin à cette copie et non à l'accès de ce programme ; on y met fin auprès de son émetteur, car `aws sso logout` efface la copie de cette machine et non la session elle-même, et la suivante est émise à partir de ce à quoi le profil se rattache, tant que cela dure
doctor-ends-premium-key =
    la clé premium : émise par le service premium de Brave, qui est aussi la seule surface qui la révoque ; `bravebot auth logout brave` met fin à la garde de cette machine et laisse la clé active là-bas
doctor-ends-gateway-token =
    un jeton porteur de passerelle : émis par { $gateway }, qui est aussi la seule surface qui le révoque ; le supprimer du fichier de réglages, supprimer le fichier que nomme le réglage `options.keyFile`, effacer la variable ou lancer `bravebot auth logout gateway` met fin à la garde de cette machine et laisse le jeton actif là-bas
doctor-ends-chatgpt-account =
    une connexion ChatGPT : émise par OpenAI pour le compte qui s'est connecté, et le jeton d'actualisation remplace le jeton d'accès sans rien demander à personne, de sorte que l'expiration du jeton d'accès met fin à cette copie et non à l'accès de ce programme ; on y met fin chez OpenAI en se déconnectant du compte ou en retirant l'accès de ce programme dans ses réglages, car `bravebot auth logout chatgpt` met fin à la garde de cette machine et laisse les jetons actifs là-bas
doctor-ends-xai-account =
    une connexion xAI : émise par xAI pour le compte qui s'est connecté, et le jeton d'actualisation remplace le jeton d'accès sans rien demander à personne. Le jeton d'accès a été émis pour 21600 secondes, observé une fois, et ce que xAI répond à un jeton au-delà n'a pas été observé, donc son expiration est tenue pour mettre fin à cette copie et non à l'accès de ce programme. Le jeton d'actualisation prend fin quand xAI le révoque, ce que son point de révocation a fait une fois le 2026-10-26, un appel que ce programme ne fait pas, car `bravebot auth logout xai` met fin à la garde de cette machine et ne met fin à rien là-bas
doctor-ends-google-account =
    une connexion Google : émise par Google pour le compte qui s'est connecté, au moyen du client OAuth que cette personne a créé, et le jeton d'actualisation remplace le jeton d'accès sans rien demander à personne, de sorte que l'expiration du jeton d'accès met fin à cette copie et non à l'accès de ce programme ; on y met fin chez Google en retirant l'accès de ce programme sur la page des autorisations du compte Google, car `bravebot auth logout google` supprime le fichier enregistré sur cette machine et ne met fin à rien là-bas
doctor-tier = niveau
doctor-tier-delegated =
    délégué : rien n'est détenu ici, et quelque chose que ce programme ne peut usurper décide de chaque usage et peut le refuser
doctor-tier-granted =
    accordé : un vrai secret, borné avant son émission à ce que l'émetteur acceptera, et appliqué là où ce programme ne peut atteindre
doctor-tier-held-briefly =
    détenu brièvement : un vrai secret dont l'émetteur applique la durée de vie plutôt que la portée
doctor-tier-held =
    détenu : un secret permanent, borné par la surface qui le révoque et par rien d'autre
doctor-noticed = détection
doctor-noticed-aws-session =
    en { $minutes } minutes environ, et seulement si quelqu'un lit le journal du compte : un appel fait avec cette session y apparaît et non ici, rien sur cette machine ne guette un tel appel, et y mettre fin avant son expiration demande une requête auprès de son émetteur
doctor-outlives = survit
doctor-outlives-aws-access-key =
    une identification de session déjà émise par STS sous cette clé d'accès, qui court jusqu'à sa propre expiration : la suppression de la clé ne l'atteint pas
doctor-outlives-chatgpt-account =
    un jeton d'accès qu'OpenAI a déjà émis à partir du jeton d'actualisation : il a été refusé en quelques secondes après la révocation du jeton d'actualisation au point de révocation d'OpenAI (un compte, une révocation, un appel que ce programme ne fait pas), et on n'a pas observé si la déconnexion du compte ou le retrait de l'accès de ce programme dans ses paramètres y met fin
doctor-outlives-xai-account =
    un jeton d'accès que xAI a déjà émis à partir du jeton d'actualisation : une requête faite juste après la révocation du jeton d'actualisation au point de révocation de xAI, un appel que ce programme ne fait pas, a été acceptée avec un jeton d'accès émis avant (un compte, une fois, le 2026-10-26), et on n'a pas observé combien de temps un tel jeton continue de fonctionner, donc il peut fonctionner jusqu'à son expiration
doctor-outlives-google-account =
    le jeton d'actualisation : il continue de fonctionner après la suppression du fichier enregistré sur cette machine, pour quiconque en détient une copie, jusqu'à ce que l'accès de ce programme soit retiré sur la page des autorisations du compte Google
doctor-binding = liaison
doctor-binding-sender-constrained =
    liée à l'émetteur de la requête : l'émetteur vérifie qui la présente, donc une copie prise sur cette machine ne sert à rien ailleurs
doctor-binding-bearer-refused =
    un secret au porteur : tout ce qui en détient une copie peut l'utiliser jusqu'à son expiration, et son émetteur n'offre aucune forme liée à celui qui la présente
doctor-binding-bearer-not-attempted =
    un secret au porteur : tout ce qui en détient une copie peut l'utiliser, et personne n'a demandé à son émetteur une forme liée à celui qui la présente
doctor-dropped = descente
doctor-dropped-refused = la contrepartie a refusé
doctor-dropped-not-attempted = personne ne l'a demandé
doctor-dropped-signing-key-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car la clé signe l'empreinte de la requête dans ce processus et rien d'autre n'est appelé à la signer
doctor-dropped-signing-key-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la clé peut faire n'est fixée avant son émission, car le service dérive sa copie d'une graine maîtresse et de cet id de clé, et on ne lui en demande pas de plus étroite
doctor-dropped-signing-key-not-minted-for-one-step =
    porte { $gate }, { $answer } : elle n'est pas émise pour une seule étape, car elle est intégrée à la version et la clé d'une version est celle de toutes les installations
doctor-dropped-aws-access-key-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce processus signe chaque requête avec la clé elle-même
doctor-dropped-aws-access-key-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la clé peut faire n'est fixée avant son émission, car STS émet une session bornée par une politique qu'AWS applique et que l'agent ne peut élargir, et rien ici ne la demande
doctor-dropped-aws-access-key-not-minted-for-one-step =
    porte { $gate }, { $answer } : elle n'est pas émise pour une seule étape, car la clé du profil est utilisée telle que l'interface AWS l'a résolue et IAM n'y met fin que lorsque quelqu'un la supprime
doctor-dropped-aws-session-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce processus signe chaque requête avec l'identification de session elle-même
doctor-dropped-aws-session-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la session peut faire n'est fixée avant son émission, car elle porte tout ce que le rôle ou l'accès SSO du profil autorise et rien ici ne demande à STS de la restreindre à cette exécution
doctor-dropped-aws-session-renewable-without-authority =
    porte { $gate }, { $answer } : l'agent la renouvelle sans autre autorisation, car ce programme demande une autre session à l'AWS CLI à chaque requête qu'il construit et l'interface l'émet à partir de ce à quoi le profil se rattache sans rien demander à personne
doctor-dropped-gateway-token-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car le jeton part dans un en-tête envoyé par ce processus et aucun mandataire n'existe pour la requête
doctor-dropped-gateway-token-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que le jeton peut faire n'est fixée avant son émission, car le bloc nomme un hôte et une variable et jamais un émetteur, donc rien ici ne peut en demander un plus étroit
doctor-dropped-premium-key-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce processus présente lui-même la clé et rien n'est sollicité pour autoriser la requête
doctor-dropped-premium-key-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la clé peut faire n'est fixée avant son émission, car le service premium n'émet qu'une clé et rien ici ne lui en demande une plus étroite
doctor-dropped-premium-key-not-minted-for-one-step =
    porte { $gate }, { $answer } : elle n'est pas émise pour une seule étape, car la clé est ce que `bravebot auth login brave` a enregistré, et elle est gardée pendant toute l'exécution
doctor-dropped-gateway-token-not-minted-for-one-step =
    porte { $gate }, { $answer } : il n'est pas émis pour une seule étape, car le jeton est ce que porte le fichier de réglages, la variable ou ce que `bravebot auth login gateway` a enregistré, et il est gardé pendant toute l'exécution
doctor-dropped-chatgpt-account-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce processus présente lui-même le jeton d'accès et rien n'est sollicité pour autoriser la requête
doctor-dropped-chatgpt-account-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la connexion peut faire n'est fixée avant son émission, car rien ici ne demande à OpenAI de la restreindre à cette exécution
doctor-dropped-chatgpt-account-renewable-without-authority =
    porte { $gate }, { $answer } : l'agent la renouvelle sans autre autorisation, car le jeton d'actualisation remplace le jeton d'accès sans rien demander à personne
doctor-dropped-xai-account-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce programme détient lui-même le jeton d'accès et rien n'est sollicité pour autoriser un usage
doctor-dropped-xai-account-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la connexion peut faire n'est fixée avant son émission, car rien ici ne demande à xAI de la restreindre à cette exécution
doctor-dropped-xai-account-renewable-without-authority =
    porte { $gate }, { $answer } : l'agent la renouvelle sans autre autorisation, car le jeton d'actualisation émis par xAI remplace le jeton d'accès sans rien demander à personne
doctor-dropped-google-account-nothing-decides-each-use =
    porte { $gate }, { $answer } : rien que l'agent ne puisse usurper ne décide de chaque usage, car ce programme présente lui-même le jeton d'accès à Google et rien n'est sollicité pour autoriser un usage
doctor-dropped-google-account-no-bound-fixed-before-issue =
    porte { $gate }, { $answer } : aucune limite sur ce que la connexion peut faire n'est fixée avant son émission, car rien ici ne demande à Google de la restreindre à cette exécution
doctor-dropped-google-account-renewable-without-authority =
    porte { $gate }, { $answer } : l'agent la renouvelle sans autre autorisation, car le jeton d'actualisation émis par Google remplace le jeton d'accès sans rien demander à personne
# La connexion ChatGPT, montrée seulement là où il y en a une d'enregistrée. Une connexion illisible
# est montrée sur la même ligne, avec la phrase qui nomme son remède. L'instant est celui où le jeton
# d'accès expire, écrit sous la forme 2026-10-22T21:05:27Z, et c'est la seule partie du fichier
# montrée : le fichier contient aussi les jetons et les identifiants, qui n'ont leur place dans aucun
# rapport que l'on colle. Un instant passé reste une connexion active, puisque le jeton est remplacé
# à sa prochaine utilisation.
doctor-chatgpt = chatgpt
doctor-chatgpt-signed-in = connecté, le jeton d'accès expire le { $expires }
doctor-xai = xai
doctor-xai-signed-in = connecté, le jeton d'accès expire le { $expires } et n'est envoyé qu'à api.x.ai, et le jeton d'actualisation n'est envoyé qu'à auth.x.ai
doctor-backend = service
doctor-backend-bedrock = AWS Bedrock
doctor-backend-aichat = Brave Leo
doctor-backend-gateway = { $gateway } (passerelle)
doctor-gateway-token = trouvé (jamais affiché)
doctor-gateway-token-stored = enregistré par bravebot auth login gateway (jamais affiché)
doctor-gateway-token-absent =
    aucun trouvé (définissez une variable nommée dans `env`, ou lancez bravebot auth login gateway { $id })
doctor-gateway-token-not-needed = aucun requis (le bloc n'en nomme aucun)
doctor-header-reserved = { $name } dans le bloc provider n'est pas envoyé : ce programme définit lui-même cet en-tête
doctor-header-not-a-name = { $name } dans le bloc provider n'est pas envoyé : ce n'est pas un nom d'en-tête
doctor-header-not-a-value = { $name } dans le bloc provider n'est pas envoyé : une valeur d'en-tête ne peut pas contenir de fin de ligne ni de caractère de contrôle
doctor-header-substitution = { $name } dans le bloc provider n'est pas envoyé : une référence à une variable n'est lue que comme valeur entière, pas à l'intérieur d'une valeur plus longue
doctor-gateway-keys = clés de passerelle
doctor-gateway-keys-unreadable =
    { $path } ne peut pas être lu, donc aucune clé qu'il contient n'est envoyée (bravebot auth login gateway le laisse tel quel)
doctor-ended = le rapport ci-dessus contient un problème qui fait échouer cette exécution
doctor-gateway-models-absent = aucun configuré (la passerelle est interrogée)
doctor-gateway-models-deployments = aucun configuré (ce service n'a pas de liste ; nommez chaque déploiement sous models)
doctor-gateway-models-compiled = { $models } (intégrés, ce service n'ayant pas de liste ; nommez tout autre modèle de la même façon)
doctor-gateway-lists-label = listes de modèles
doctor-gateway-whitelist = la liste blanche nomme { $count } des modèles listés par la passerelle, et les autres sont masqués
doctor-gateway-blacklist = la liste noire masque { $count } des modèles listés par la passerelle
doctor-region = région
doctor-profile = profil
doctor-profile-absent = identifiants par défaut
doctor-aws-session = session
doctor-aws-signed-in = connecté
doctor-aws-signed-out = non connecté (lancez `bravebot auth login bedrock`)
doctor-aws-no-profile = profil inconnu de l'AWS CLI (elle a { $available })
doctor-aws-no-profiles = profil inconnu, et l'AWS CLI n'en a aucun (lancez `aws configure sso`)
doctor-aws-no-cli = inconnu (l'AWS CLI n'est pas installée)
doctor-aws-undecodable = inconnu (l'AWS CLI a répondu par autre chose qu'un identifiant)
doctor-tiers = modèles
doctor-tiers-absent = aucun configuré (définir ANTHROPIC_DEFAULT_OPUS_MODEL)
doctor-settings = réglages
doctor-settings-names = { $names }
doctor-settings-absent = aucun settings.json
doctor-scrub-pattern = par motif
doctor-scrub-pattern-matched = { $pattern } a retenu { $variable }, qu'aucun programme lancé par cet agent ne reçoit
doctor-permissions = permissions
doctor-permissions-absent = aucune règle
doctor-permissions-count =
    { $count ->
        [one] { $count } règle
       *[other] { $count } règles
    }
doctor-permissions-unreadable = règle illisible
doctor-skill-key-unread = clé non lue
doctor-skill-keys-unread =
    { $count ->
        [one] { $skill } déclare { $keys }, que rien ici ne lit
       *[other] { $skill } déclare { $keys }, dont rien ici ne lit aucune
    }
doctor-definition-keys-unread =
    { $count ->
        [one] { $definition } déclare { $keys }, que rien ici ne lit
       *[other] { $definition } déclare { $keys }, dont rien ici ne lit aucune
    }
doctor-settings-no-variables = settings.json, ne nommant aucune variable
doctor-settings-layer = couche
doctor-settings-override = remplacement
doctor-settings-overridden = { $name } depuis { $path }
doctor-settings-ignored = ignoré
doctor-settings-vetting-ignored =
    vetting.auto dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json
doctor-settings-provider-ignored =
    provider dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-provider-port-refused =
    provider { $id } n'est pas utilisé : son baseURL écrit un port qui n'est pas un nombre jusqu'à 65535 (trouvé "{ $port }")
doctor-region-refused =
    la région Bedrock « { $region } » provenant de { $source } n'est pas utilisée : une région s'écrit en lettres minuscules, chiffres et tirets, comme us-east-1
doctor-region-source-exported = la variable AWS_REGION exportée dans l'environnement
doctor-region-source-env-block = AWS_REGION dans le bloc env d'un fichier de paramètres
doctor-region-source-env-block-of = AWS_REGION dans le bloc env de { $path }
doctor-region-source-managed = AWS_REGION imposée par le fichier de la machine
doctor-region-source-provider-entry = options.region de l'entrée amazon-bedrock sous provider
doctor-settings-model-ignored =
    model dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-default-model-ignored =
    { $name } dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-advisor-ignored =
    advisorModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-image-model-ignored =
    imageModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-image-gif-ignored =
    imageGif dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-fallback-ignored =
    fallbackModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-summary-ignored =
    summaryModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-plan-ignored =
    planModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-processor-ignored =
    processorModel dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-commit-message-ignored =
    commitMessage dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-voice-ignored =
    voice dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings, donc aucun
    fournisseur, point de terminaison, modèle ni voix indiqué là n'est utilisé pour une session vocale
doctor-settings-agent-ignored =
    agent dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-style-ignored =
    style dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-language-ignored =
    language dans { $path } n'est pas appliqué : il n'est lu que depuis ~/.bravebot/settings.json
doctor-settings-language-unmatched =
    language { $language } dans ~/.bravebot/settings.json ne désigne aucun catalogue, il choisit donc { $reference } ; les catalogues sont { $available }
doctor-settings-retrieval-ignored =
    retrieval dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-mcp-classes-ignored =
    mcpClasses dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings, donc un
    dépôt ne peut ni déclarer ni modifier une classe de capacités
doctor-settings-acp-workers-ignored =
    acpWorkers dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings, donc un
    dépôt ne peut pas déclarer un programme auquel confier des tâches
doctor-settings-ask-idle-ignored =
    askIdleSeconds dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-start-in-auto-ignored =
    permissions.startInAuto dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-slash-commands-ignored =
    acp.slashCommands dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
# Un nom de run.scrubEnv peut empêcher une restriction de s'appliquer à un programme autant qu'un
# secret de lui parvenir : la liste d'une copie de travail n'est pas lue et ses noms ne retirent rien.
doctor-settings-scrub-env-ignored =
    run.scrubEnv dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings, et aucun de ses noms n'est retiré
doctor-settings-references-ignored =
    references dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
doctor-settings-attribution-ignored =
    attribution dans { $path } n'est pas appliqué : il n'est lu que depuis
    ~/.bravebot/settings.json et depuis le fichier nommé par --settings
# retentionDays n'est lu que dans le fichier de la personne elle-même, car une copie de travail qui
# choisirait quand ses enregistrements sont supprimés les supprimerait par le seul fait d'être
# ouverte. Une ligne qui ne fait rien mérite qu'on le dise.
doctor-settings-retention-ignored =
    retentionDays dans { $path } n'est pas appliqué : il n'est lu que dans ~/.bravebot/settings.json
doctor-settings-tip-of-the-day-ignored =
    tipOfTheDay dans { $path } n'est pas appliqué : il n'est lu que dans le fichier de réglages personnel
# Une clé qu'une copie de travail ne peut pas nommer et qui n'a pas de message propre ci-dessus, de
# sorte qu'une clé ajoutée à la table est signalée avant que ses mots soient écrits.
doctor-settings-home-only-ignored =
    { $key } dans { $path } n'est pas appliqué : il n'est lu que dans les réglages de la personne elle-même
# La limite de dépense est la seule clé qu'une copie de travail peut nommer, et seulement pour
# l'abaisser. Une valeur qui supprime la limite de la personne, la relève ou compte dans une autre
# unité est écartée, de sorte que la question sur la dépense est posée au chiffre que la personne a écrit.
doctor-settings-limit-ignored =
    limit dans { $path } n'est pas appliqué : il peut abaisser la limite de ~/.bravebot/settings.json et ne peut ni la supprimer, ni la relever, ni la compter dans une autre unité
# Une copie de travail peut poser la question avant la limite plus tôt, et non plus tard, de sorte
# qu'une part plus petite que celle de la personne, ou une valeur qui ne se lit pas comme une part,
# est écartée et la part de la personne reste.
doctor-settings-limit-ask-percent-left-ignored =
    limitAskPercentLeft dans { $path } n'est pas appliqué : il peut relever la part de la limite restante de ~/.bravebot/settings.json, ce qui pose la question plus tôt, et ne peut ni l'abaisser ni la supprimer
# Une copie de travail peut désactiver la vérification de mise à jour au démarrage et ne peut pas la
# réactiver : un `true` posé sur le `false` de la personne est écarté et la vérification reste désactivée.
doctor-settings-update-check-ignored =
    updateCheck dans { $path } n'est pas appliqué : il peut désactiver la vérification de mise à jour et ne peut pas la réactiver une fois qu'elle a été désactivée par ~/.bravebot/settings.json, le fichier nommé par --settings ou le fichier du projet
# Une copie de travail peut désactiver les liens `bravebot://` et ne peut pas les réactiver : un
# `true` posé sur le `false` de la personne est écarté et les liens restent refusés.
doctor-settings-deep-links-ignored =
    deepLinks dans { $path } n'est pas appliqué : il peut désactiver les liens et ne peut pas les réactiver une fois qu'ils ont été désactivés par ~/.bravebot/settings.json, le fichier nommé par --settings ou le fichier du projet
# Une copie de travail peut laisser les suggestions de suite désactivées et ne peut pas les activer : un
# `true` est écarté et aucune requête de suggestion n'est faite après un tour, que les réglages de la
# personne indiquent `false` ou n'indiquent rien.
doctor-settings-suggestions-ignored =
    suggestions dans { $path } n'est pas appliqué : il peut laisser les suggestions désactivées et ne peut pas les activer, ce que seuls ~/.bravebot/settings.json et le fichier nommé par --settings peuvent faire
# Une copie de travail peut désactiver le récapitulatif automatique d'une session laissée de côté et
# ne peut pas le réactiver : un `true` posé sur le `false` de la personne est écarté et aucun
# récapitulatif n'est demandé au retour dans le terminal.
doctor-settings-away-summary-ignored =
    awaySummaryEnabled dans { $path } n'est pas appliqué : il peut désactiver le récapitulatif automatique et ne peut pas le réactiver une fois qu'il a été désactivé par ~/.bravebot/settings.json, le fichier nommé par --settings ou le fichier du projet
# Une copie de travail peut désactiver la capture de la souris et ne peut pas la réactiver : un
# `true` posé sur le `false` de la personne est écarté et le terminal garde sa propre sélection et sa
# propre molette.
doctor-settings-tui-mouse-ignored =
    tui.mouse dans { $path } n'est pas appliqué : il peut désactiver la capture de la souris et ne peut pas la réactiver une fois qu'elle a été désactivée par ~/.bravebot/settings.json, le fichier nommé par --settings ou le fichier du projet
# Une copie de travail peut désactiver le menu du clic droit et ne peut pas le réactiver : un `true`
# posé sur le `false` de la personne est écarté et un clic droit n'ouvre aucun menu.
doctor-settings-tui-context-menu-ignored =
    tui.contextMenu dans { $path } n'est pas appliqué : il peut désactiver le menu du clic droit et ne peut pas le réactiver une fois qu'il a été désactivé par ~/.bravebot/settings.json, le fichier nommé par --settings ou le fichier du projet
# Une copie de travail peut abaisser la taille au-delà de laquelle les outils d'un serveur sont proposés
# par leur nom, et ne peut ni la relever ni indiquer une valeur lue comme une absence de taille : une
# telle valeur est écartée et la taille de la personne reste en vigueur.
doctor-settings-defer-mcp-tools-ignored =
    deferMcpToolsAbove dans { $path } n'est pas appliqué : il peut abaisser la taille de ~/.bravebot/settings.json et ne peut ni la relever, ni la supprimer
# La durée de cache la plus longue est facturée à un tarif d'écriture plus élevé : une copie de travail
# peut demander 5m et ne peut pas demander 1h, que seuls les réglages de la personne et le fichier
# nommé par --settings peuvent choisir.
doctor-settings-prompt-cache-ttl-ignored =
    promptCacheTtl dans { $path } n'est pas appliqué : il peut demander 5m et ne peut pas demander 1h, ce que seuls ~/.bravebot/settings.json et le fichier nommé par --settings peuvent faire
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# démarrer une équipe de délégués qui partagent un tableau de tâches, ce que seuls les réglages de la
# personne et le fichier nommé par --settings peuvent faire.
doctor-settings-swarm-ignored =
    swarm dans { $path } n'est pas appliqué : une équipe de délégués n'est démarrée que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir combien de messages le tableau d'une équipe accepte, ce que seuls les réglages de la
# personne et le fichier nommé par --settings peuvent faire.
doctor-settings-swarm-message-allowance-ignored =
    swarmMessageAllowance dans { $path } n'est pas appliqué : le nombre de messages qu'accepte le tableau d'une équipe n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir la profondeur de l'arbre de délégués, ce que seuls les réglages de la personne et le
# fichier nommé par --settings peuvent faire.
doctor-settings-max-delegate-depth-ignored =
    maxDelegateDepth dans { $path } n'est pas appliqué : le nombre de niveaux de délégués d'un tour n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir combien de tours un délégué peut faire, ce que seuls les réglages de la personne et le
# fichier nommé par --settings peuvent faire.
doctor-settings-max-delegate-rounds-ignored =
    maxDelegateRounds dans { $path } n'est pas appliqué : le nombre de tours qu'un délégué peut faire n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir combien de messages une tâche peut envoyer à une autre tâche, ce que seuls les réglages
# de la personne et le fichier nommé par --settings peuvent faire.
doctor-settings-swarm-messages-per-task-ignored =
    swarmMessagesPerTask dans { $path } n'est pas appliqué : le nombre de messages qu'une tâche d'une équipe peut envoyer à une autre tâche n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir combien de messages une tâche peut garder non lus, ce que seuls les réglages de la
# personne et le fichier nommé par --settings peuvent faire.
doctor-settings-swarm-messages-held-unread-ignored =
    swarmMessagesHeldUnread dans { $path } n'est pas appliqué : le nombre de messages qu'une tâche d'une équipe peut garder non lus n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# choisir la longueur d'un message d'équipe, ce que seuls les réglages de la personne et le fichier
# nommé par --settings peuvent faire.
doctor-settings-swarm-message-characters-ignored =
    swarmMessageCharacters dans { $path } n'est pas appliqué : le nombre de caractères d'un message d'équipe n'est fixé que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Le fichier d'une copie de travail arrive avec le clone et n'est qu'un contenu : il ne peut pas
# déclarer les réserves qui limitent combien de tâches d'une équipe tournent à la fois d'un tableau
# à l'autre, ce que seuls les réglages de la personne et le fichier nommé par --settings peuvent faire.
doctor-settings-resource-pools-ignored =
    resourcePools dans { $path } n'est pas appliqué : les réserves qui limitent combien de tâches tournent à la fois ne sont déclarées que par ~/.bravebot/settings.json et le fichier nommé par --settings
doctor-settings-organizations-ignored =
    organizations dans { $path } n'est pas appliqué : une organisation de délégués n'est définie que par ~/.bravebot/settings.json et le fichier nommé par --settings
# Dit une fois, quand le tableau d'une équipe refuse un message pour la première fois parce que le
# quota de la personne est épuisé.
swarm-allowance-spent =
    L'essaim a envoyé autant de messages que swarmMessageAllowance en permet ({ $allowance }) et refuse donc les nouveaux. Les messages déjà envoyés sont toujours remis et les tâches continuent.
# Dit quand les messages entre les délégués d'une équipe sont nombreux et qu'aucune tâche n'est terminée.
# { $pairs } est la liste des paires d'identifiants les plus actives, écrites par swarm-traffic-pair.
swarm-traffic-high =
    L'essaim a envoyé { $messages } messages en { $minutes } minutes, dont { $refused } refusés, et aucune tâche n'est terminée. Paires les plus actives : { $pairs }. Ses délégués peuvent tourner en boucle. Rien n'a été arrêté.
swarm-traffic-pair = { $from } vers { $to } : { $sent } envoyés, { $refused } refusés
# Une clé qu'une copie de travail ne peut que restreindre et qui n'a pas de message propre ci-dessus,
# de sorte qu'une clé ajoutée à la table est signalée avant que ses mots soient écrits.
doctor-settings-narrowed-ignored =
    { $key } dans { $path } n'est pas appliqué : il ne peut que restreindre ce que les réglages de la personne elle-même indiquent, et cette valeur ne le fait pas
# Le balayage qui supprime les anciens enregistrements de session, les index du serveur de langage et
# les constats attend tant que la durée demandée ne peut pas être déterminée, et ne supprime rien,
# afin que la personne qui a fixé une durée ne se voie pas appliquer à la place celle qui est intégrée.
doctor-retention = conservation
doctor-retention-paused =
    rien n'est supprimé pour cause d'âge tant que { $path } n'est pas lisible et que retentionDays n'y est pas un nombre entier de jours supérieur à zéro
doctor-settings-narrowing-ignored =
    { $key } dans { $path } n'est pas un booléen, il est donc lu comme absent et ne refuse rien
doctor-run-network = réseau de run
doctor-run-network-closed = fermé, sauf pour les étapes qui téléchargent ou joignent un dépôt distant ({ $source })
doctor-settings-network-ignored =
    run.network « open » dans { $path } n'est pas suivi : une copie de travail peut fermer le réseau, jamais l'ouvrir
doctor-settings-network-unreadable =
    run.network dans { $path } n'est ni open ni closed, donc il est lu comme absent
doctor-managed-network-unreadable =
    run.network dans { $path } n'est ni open ni closed, donc le réseau est fermé
doctor-managed-retrieval-unreadable =
    retrieval dans { $path } n'est pas un bloc dont enabled est un booléen, donc il est lu comme absent et n'épingle rien
doctor-sandbox-filesystem = système de fichiers du bac à sable
doctor-sandbox-filesystem-entry = { $key } { $path } ({ $source })
doctor-sandbox-filesystem-refused = { $key } { $path } n'est pas appliqué : { $reason } ({ $source })
doctor-sandbox-filesystem-source-flag = une option de la ligne de commande
doctor-sandbox-hosts = réseau du bac à sable
doctor-sandbox-hosts-denied-not-a-host =
    sandbox.network.deniedHosts { $entry } ({ $source }) n'est pas un nom d'hôte, donc une étape avec accès au réseau est refusée tant qu'il n'est pas retiré
doctor-settings-sandbox-filesystem-ignored =
    sandbox.filesystem.{ $key } dans { $path } n'est pas suivi : une copie de travail peut refuser un accès, jamais en ajouter, donc il est lu seulement dans ~/.bravebot/settings.json, le fichier nommé par --settings et le fichier géré
doctor-settings-sandbox-misshapen =
    sandbox.filesystem.{ $key } dans { $path } n'est pas une liste de chaînes, donc il est lu comme absent
doctor-settings-sandbox-hosts-ignored =
    sandbox.network.{ $key } dans { $path } n'est pas suivi : une copie de travail peut refuser un hôte, jamais en autoriser un, donc il est lu seulement dans ~/.bravebot/settings.json, le fichier nommé par --settings et le fichier géré
doctor-settings-sandbox-hosts-misshapen =
    sandbox.network.{ $key } dans { $path } n'est pas une liste de chaînes (onUnlisted : ask ou refuse), donc il est lu comme absent
doctor-settings-git-identities-ignored =
    git.identities dans { $path } n'est pas suivi : une copie de travail ne peut pas choisir la clé qu'un push propose, donc il est lu seulement dans ~/.bravebot/settings.json et le fichier nommé par --settings hors de l'espace de travail
doctor-settings-git-identities-misshapen =
    { $key } dans { $path } n'est pas lu : git.identities associe un nom <hôte>/<propriétaire> au chemin d'un fichier de clé publique
doctor-settings-git-identities-key-refused =
    { $key } dans { $path } désigne { $value }, qui n'est pas une clé qu'un push peut recevoir : ce doit être un fichier *.pub ordinaire hors de tout emplacement d'identifiants autre que ~/.ssh, comme ~/.aws, sans ', % ni $ dans son chemin, donc ssh propose sa clé par défaut pour ce propriétaire
doctor-managed-sandbox-misshapen =
    sandbox.filesystem.{ $key } dans { $path } n'est pas une liste de chaînes, donc il n'impose rien
doctor-managed-sandbox-unread =
    sandbox.filesystem.{ $key } { $path } n'est pas lu : { $managed } impose cette liste
sandbox-rule-no-home = il commence par ~ et cette session ne nomme aucun dossier personnel
sandbox-rule-climbs = il sort du dossier dont il est lu, ou contient .. là où il ne peut pas être jugé
sandbox-rule-glob-on-a-write = un joker s'applique aux lectures et pas aux écritures
sandbox-rule-confines-nothing = une écriture sur le dossier personnel ou sur tout le système de fichiers ne confine rien
sandbox-rule-private-key = aucune liste n'ajoute d'accès à ~/.ssh, où se trouve une clé privée
sandbox-rule-state-directory = aucune liste n'ajoute d'accès au dossier d'état, où se trouvent les clés de la passerelle (~/.bravebot, ou le dossier que BRAVEBOT_HOME désigne à la place), sauf pour lire son dossier sessions
sandbox-rule-holds-credentials = sur cette plateforme, une ligne sur un dossier donne accès à tout ce qu'il contient, donc aucune liste n'ajoute un dossier qui contient un emplacement d'identifiants comme ~/.ssh, ~/.aws ou le dossier d'état
sandbox-rule-too-broad = son joker a regardé plus du disque qu'un motif ne le peut, donc ce qu'il désigne est inconnu
sandbox-rule-names-a-variable = il commence par une variable, et aucune variable n'est développée dans un chemin, donc il serait lu comme un chemin relatif au dossier de la session ; écrivez le chemin en entier, ou commencez-le par ~/
sandbox-rule-names-a-network-path = il désigne un chemin réseau, \\hôte\partage, et ouvrir un chemin sur un hôte fait se connecter cette machine à cet hôte, donc il est refusé d'après son texte et jamais consulté
sandbox-rule-overridden = une autre entrée décide de ce chemin : un refus au même chemin, ou un refus écrit par le fichier géré
sandbox-rule-cannot-subtract = cette plateforme ne peut pas retenir un chemin situé dans un dossier accordé à chaque étape, donc une étape est refusée au lieu d'être lancée avec le chemin accessible
doctor-settings-allow-ignored =
    la règle allow { $rule } dans { $path } n'est pas accordée : une règle allow répond à une
    invite, le fichier d'un projet la propose donc et vous l'accordez au démarrage d'une session
doctor-settings-granted = accordée
doctor-settings-allow-granted =
    la règle allow { $rule } dans { $path } est accordée pour ce répertoire
doctor-settings-unread = clé non lue
doctor-settings-unread-key =
    { $key } dans { $path } n'est pas lu par cette version : il ne configure rien et ne restreint rien
doctor-settings-unread-bypass =
    { $key } dans { $path } n'est pas lu par cette version, donc le mode bypass reste accessible : la clé
    qui le rend inaccessible est permissions.bypassUnreachable
doctor-settings-mcp-declared =
    { $key } dans { $path } déclare un serveur MCP, ce que seul ~/.bravebot/mcp.json peut faire :
    rien de ce qu'il contient n'est démarré
doctor-settings-sandbox-ignored =
    sandbox.mode { $mode } dans { $path } n'est pas appliqué : le fichier d'un projet ne peut demander que strict, et les autres modes sont lus uniquement dans ~/.bravebot/settings.json et dans le fichier que --settings nomme
doctor-settings-sandbox-strict-ignored =
    sandbox.mode strict dans { $path } n'est pas appliqué : strict laisse les programmes écrire dans les répertoires de la session, ce que { $mode } depuis { $held } ne permet pas, et un fichier situé dans l'espace de travail ne peut pas assouplir le mode
doctor-settings-sandbox-unreadable =
    sandbox.mode dans { $path } n'est ni strict, ni read-only, ni workspace-write, ni off : il est lu comme absent et la valeur par défaut s'applique
doctor-sandbox-mode = mode du bac à sable
doctor-sandbox-default = { $mode } (par défaut)
doctor-sandbox-from = { $mode } depuis { $path }
doctor-managed = géré
doctor-managed-pinned = { $names } depuis { $path }
doctor-managed-nothing = { $path }, n'épinglant rien
doctor-mcp-servers =
    serveurs MCP déclarés dans { $path }, pour une session démarrée dans { $project }
doctor-mcp-none =
    aucun serveur MCP n'est déclaré dans { $path }, pour une session démarrée dans { $project }
doctor-state-directory = répertoire d'état { $path }, depuis { $variable }
doctor-state-directory-logs = journaux de diagnostic { $path }
doctor-state-directory-unprotected = non restreint
doctor-state-directory-permissions =
    l'historique des invites, les enregistrements de session et les choix retenus portent les
    permissions de votre répertoire de profil
# Une valeur qui n'est pas un chemin absolu ne désigne aucun répertoire, donc le répertoire d'état est
# celui que donne le répertoire de profil, et le rapport ci-dessus dit que `HOME` l'a nommé. Sans cette
# ligne, quelqu'un qui a défini la variable et n'en voit aucun effet n'a rien qui lui dise qu'elle a
# été lue puis écartée. Seul le nom de la variable est dit, comme pour les variables de proxy, car une
# valeur peut contenir des identifiants.
doctor-state-directory-passed-over = écartée
doctor-state-directory-passed-over-detail =
    { $variable } n'est pas un chemin absolu, donc elle ne désigne aucun répertoire
doctor-state-directory-absent = aucun répertoire d'état : { $variables } ne nomme rien
doctor-state-directory-not-kept = non conservés
doctor-state-directory-forgotten =
    les sessions et --resume, l'historique des invites, le modèle et le thème que vous choisissez
doctor-state-directory-not-read = non lus
doctor-state-directory-your-own =
    vos propres réglages, compétences et instructions permanentes ; ceux d'une copie de travail
    s'appliquent quand même
doctor-state-directory-remedy = pour les garder
doctor-state-directory-set-profile = réglez { $variables } sur un répertoire à vous
doctor-confinement = confinement { $level }
confinement-kernel = imposé par le noyau
confinement-partial = partiel
confinement-none = aucun
confinement-with-mode = { $level }, bac à sable { $mode }
confinement-with-mode-off = { $level }, bac à sable off : les programmes s'exécutent sans confinement
doctor-mechanisms = mécanismes
doctor-network-denial = refus réseau
doctor-kernel-enforced = imposé par le noyau
doctor-not-enforced = NON imposé
doctor-confinement-unavailable = confinement indisponible
doctor-no-network-namespace = espaces de noms réseau : indisponibles ({ $reason }). Une étape sans réseau, ou limitée par sandbox.network.allowedHosts, est refusée ici. Autorisez les espaces de noms utilisateur non privilégiés pour utiliser l'un ou l'autre.
doctor-sockets-with-a-path-reachable = sockets unix avec un chemin : accessibles. Landlock sur ce noyau est antérieur à l'ABI 9 (Linux 7.1), donc une étape en mode bac à sable workspace-write, et un serveur MCP local quel que soit le mode, atteint chacun de ces sockets, dont le D-Bus de l'utilisateur, SSH_AUTH_SOCK et docker.sock. Une étape en mode strict ou read-only est refusée ici.
doctor-network = réseau
doctor-trust-roots = racines de confiance
doctor-trust-roots-bundled = intégrées ({ $variables } en désigne d'autres)
doctor-trust-roots-named = { $paths }
doctor-trust-roots-none = aucune, donc toute connexion échouera
doctor-trust-roots-unusable = inutilisable
doctor-proxy = proxy
doctor-proxy-absent = aucun ({ $variables } en désigne un, en majuscules ou en minuscules)
doctor-proxy-in-force = { $proxy }
doctor-proxy-authenticated = { $proxy } (avec un identifiant, jamais affiché)
doctor-proxy-unsupported = { $protocol } n'est pas pris en charge par cette version, les requêtes sont directes
doctor-proxy-unparseable = pas un proxy
doctor-proxy-unparseable-detail = { $variable } contient une valeur qui ne peut pas être lue comme une adresse de proxy, elle n'est donc pas la route utilisée (sa valeur n'est jamais affichée)
doctor-no-proxy = sans proxy
doctor-client-certificate = certificat client
doctor-client-certificate-loaded = { $certificate }, clé { $key } (chargé ; la clé n'est jamais affichée)
doctor-client-certificate-refused = désigné et inutilisable, donc toute connexion TLS sera refusée
doctor-client-certificate-unusable = inutilisable
doctor-client-passphrase = phrase secrète de la clé
doctor-client-passphrase-given = fournie dans { $variable } (la valeur n'est jamais affichée)
doctor-client-passphrase-absent = aucune dans { $variable }, donc une clé chiffrée ne peut pas être ouverte
doctor-network-file = indiqué dans
doctor-network-file-detail = { $names } depuis { $path }
doctor-network-file-ignored = ignoré
doctor-network-file-ignored-detail = { $name } dans { $path } est un fichier du dépôt, il ne décide donc rien


## Une règle de permission que cette version n'a pas pu appliquer

# Dit partout où une règle écartée est signalée : par `doctor`, sous l'étiquette ci-dessus, et
# comme note dans la session qui a lu le fichier. L'entrée est citée telle que le fichier l'a
# écrite, parce que la retrouver est tout l'intérêt d'en être averti.
permission-rule-unreadable = '{ $rule }' { $problem }
# La même, pour une valeur que chaque fichier de réglages aurait pu écrire, d'où le fichier nommé.
permission-rule-unreadable-in = '{ $rule }' dans { $path } { $problem }
permission-rule-not-a-line = n'est pas une règle ; une règle est une ligne de texte
permission-rule-empty = est vide
permission-rule-unclosed-bracket = n'a pas sa parenthèse fermante
permission-rule-unknown-family = ne nomme aucune famille d'outils de cet agent ; utilisez Read, Edit, Bash, WebFetch, WebSearch, Mcp ou Event
permission-rule-empty-brackets = a des parenthèses vides ; enlevez-les pour viser toute utilisation
permission-rule-empty-quoted-name = a des guillemets doubles autour de rien, et aucun fichier n'a un nom vide ; enlevez les parenthèses pour viser toute utilisation, ou mettez le nom du fichier entre les guillemets
permission-rule-whitespace-at-an-end = a un caractère blanc au début ou à la fin de son chemin, qui ferait partie du nom d'un fichier ; enlevez-le, ou mettez tout le chemin entre guillemets doubles pour viser le nom tel qu'il est écrit
permission-rule-unclosed-quote = a un guillemet qui n'est jamais fermé, donc elle n'est comparée qu'avec ses caractères tels qu'ils sont écrits, et non comme une ligne tapée ; fermez-le, ou écrivez \' ou \" pour un guillemet qui fait partie d'un mot
permission-rule-trailing-backslash = se termine par une barre oblique inverse suivie de rien, donc elle n'est comparée qu'avec ses caractères tels qu'ils sont écrits, et non comme une ligne tapée ; enlevez-la, ou écrivez \\ pour une barre oblique inverse
permission-rule-unanchored = a besoin d'un répertoire personnel ou d'un répertoire de réglages pour indiquer vers quoi elle pointe
permission-rule-climbs = contient .. là où il ne peut pas être résolu : il sort du haut du système de fichiers, ou suit un segment contenant un * ; écrivez le chemin sans lui
permission-rule-not-a-domain-rule = a besoin d'un domaine ; écrivez WebFetch(domain:example.com)
permission-rule-no-domain-named = ne nomme aucun domaine après 'domain:'
permission-rule-not-a-host = a un port, un schéma, un chemin ou un autre texte qui n'est pas un hôte après 'domain:' ; écrivez un nom d'hôte ou une adresse seul, comme WebFetch(domain:example.com) ou WebFetch(domain:[::1])
permission-rule-not-a-tool-rule = a besoin d'un serveur, ou d'un serveur et de l'un de ses outils ; écrivez Mcp(weather) ou Mcp(weather:get_forecast)
# Un bloc permissions, ou sa liste deny, ask ou allow, écrit autrement qu'en liste. Les règles
# qu'un autre fichier de réglages a écrites restent en vigueur, d'où « n'en retire aucune ».
permission-rule-not-a-list = n'ajoute aucune règle et n'en retire aucune ; les règles s'écrivent en liste, par exemple "deny": ["Read(./.env)"]


background-job-finished = `{ $command }` s'est terminé en arrière-plan : { $outcome }

session-message-heading = message de la session { $from } ({ $name }) · { $label }
session-message-sent-heading = message à la session { $to } ({ $name }) · { $label }

session-message-kept = ses mots ont été gardés à l'écart du planificateur et ne sont pas dans cet enregistrement

ceiling-stop-in-call = le modèle a atteint sa limite de sortie de { $tokens } jetons en écrivant un appel à { $tool }, qui n'a donc pas été fait ; il lui est demandé de faire le travail en plus petites parties
ceiling-stop-in-a-call = le modèle a atteint sa limite de sortie de { $tokens } jetons en écrivant un appel d'outil, qui n'a donc pas été fait ; il lui est demandé de faire le travail en plus petites parties
ceiling-stop-thinking = le modèle a atteint sa limite de sortie de { $tokens } jetons en réfléchissant, avant d'avoir rien écrit ; il lui est redemandé
ceiling-stop-silent = le modèle a atteint sa limite de sortie de { $tokens } jetons avant d'avoir rien écrit ; il lui est redemandé
ceiling-stop-thinking-lower = le modèle a atteint sa limite de sortie de { $tokens } jetons en réfléchissant, avant d'avoir rien écrit ; il lui est redemandé avec l'effort { $lower } au lieu de { $level }, pour une requête
fallback-model-in-use = { $from } a échoué ({ $category }) ; ce tour passe à { $to }
# Pareil quand l'échec est celui du compte ChatGPT, qui est dit dans sa propre phrase.
fallback-model-in-use-account = { $from } a échoué ({ $problem }) ; ce tour passe à { $to }
# Ce que compte une limite, sous la forme du nom que les phrases suivantes complètent.
limit-unit-tokens = jetons
limit-unit-credits = crédits
# La question posée quand la session a dépensé autant que sa limite le permet.
spend-limit-header = Limite
spend-limit-reached = Cette session a dépensé { $spent } { $unit }, ce qui atteint sa limite de { $limit }.
spend-limit-how-to-raise = Pour continuer sous une nouvelle limite, répondez avec vos propres mots par un chiffre en jetons, comme 2m.
spend-limit-how-to-raise-credits = Pour continuer sous une nouvelle limite, répondez avec vos propres mots par un chiffre en crédits, comme 200.
spend-limit-not-a-limit = { $text } n'est pas une limite supérieure aux { $spent } { $unit } dépensés. Utilisez un nombre entier, suivi de k ou de m pour des milliers ou des millions.
spend-limit-stop = S'arrêter ici
spend-limit-without-a-limit = Continuer sans limite
spend-limit-raised = la limite de la session est maintenant de { $limit } { $unit }
spend-limit-lifted = la session n'a plus de limite
spend-limit-stopped = arrêté à la limite de la session : { $spent } { $unit } dépensés pour une limite de { $limit }
# Posée une fois, avant la limite, quand ce qui en reste est au plus la part choisie par la personne.
spend-limit-ahead = Cette session a dépensé { $spent } sur sa limite de { $limit } { $unit }, et il en reste { $left }. Continuer sous cette limite, ou s'arrêter ici.
spend-limit-go-on = Continuer sous cette limite
spend-limit-stopped-ahead = arrêté avant la limite de la session : { $spent } { $unit } dépensés pour une limite de { $limit }
# Ce que dit une exécution arrêtée par une limite que son auteur lui a donnée, avant le cycle ou la requête qu'elle aurait faits.
run-limit-rounds = arrêt à la limite de cycles d'appels d'outils ({ $most }) : le planificateur en a demandé un autre, qui n'a pas été exécuté
run-limit-tokens = arrêt à la limite de jetons ({ $most }) : { $spent } ont été dépensés et la requête suivante n'a pas été envoyée
run-limit-seconds = arrêt à la limite de secondes ({ $most }) : { $spent } s'étaient écoulées et la requête suivante n'a pas été envoyée
# Ce que dit une exécution qui a répondu à une limite que son auteur lui a donnée : la requête suivante devait l'atteindre, la dernière a donc été envoyée sans outils.
run-limit-wrapped-up-tokens = limite de jetons ({ $most }) atteinte avec { $spent } dépensés : l'exécution a dû répondre sans outils, et voici cette réponse
# Dit parmi les lignes d'un cycle quand la requête suivante doit atteindre la limite de jetons que son auteur a donnée à l'exécution.
run-limit-wrap-up-narration = { $spent } des { $most } jetons que cette exécution peut dépenser sont dépensés, il lui reste donc une requête, sans outils, pour répondre avec ce qu'elle a
repeated-call-refused = { $tool } n'a pas été exécuté : le même appel { $count } fois de suite
ceiling-stop-answer-now = le modèle a atteint sa limite de sortie de { $tokens } jetons ; il lui est demandé une réponse plus courte
ceiling-stop-ends-in-call = le modèle a de nouveau atteint sa limite de sortie de { $tokens } jetons en écrivant un appel à { $tool }, qui n'a donc pas été fait, et cette réponse s'arrête là où elle s'est arrêtée ; relevez BRAVEBOT_OUTPUT_BUDGET ou demandez moins en un seul tour
ceiling-stop-ends-in-a-call = le modèle a de nouveau atteint sa limite de sortie de { $tokens } jetons en écrivant un appel d'outil, qui n'a donc pas été fait, et cette réponse s'arrête là où elle s'est arrêtée ; relevez BRAVEBOT_OUTPUT_BUDGET ou demandez moins en un seul tour

hook-not-started = le hook { $moment } `{ $program }` n'a pas pu être démarré ({ $detail })
hook-failed = le hook { $moment } `{ $program }` s'est mal terminé ({ $status })
hook-stopped =
    le hook { $moment } `{ $program }` tournait encore après { $seconds } secondes et a été
    arrêté


## Importer un service de modèle configuré par Claude Code ou opencode, ou servi par un Ollama, un LM Studio ou un llama-server lancé

import-found = { $source } configure un service de modèle que bravebot peut utiliser, dans { $files }.
import-found-exported =
    { $source } configure un service de modèle que bravebot peut utiliser, dans l'environnement de ce processus.
import-found-keys =
    Une clé d'API pour un service de modèle que bravebot peut utiliser est exportée dans l'environnement de ce processus.
import-found-running = { $source } tourne à { $url } et sert des modèles que bravebot peut utiliser.
import-window = le serveur l'a chargé avec une fenêtre de contexte de { $window } jetons
import-ollama-window-small = Chaque requête demande à Ollama la fenêtre avec laquelle le modèle a été entraîné, jusqu'à { $assumed } jetons, donc il recharge le modèle avec cette fenêtre plutôt que d'abandonner les premiers tours. Une fenêtre plus grande prend plus de mémoire : définissez contextWindow sur l'entrée ci-dessous pour en demander moins.
import-lm-studio-window-small = Une conversation plus longue que cette fenêtre ne tient pas dans le modèle tel que LM Studio l'a chargé, donc l'entrée ci-dessous l'enregistre comme contextWindow et une conversation est gardée sous cette fenêtre plutôt que sous { $assumed } jetons. Chargez le modèle avec une longueur de contexte plus grande dans LM Studio pour en garder davantage.
import-adds = L'import ajoute ceci à { $file } :
import-adds-gateway = provider.{ $id }, joignable à { $endpoint } : { $entry }
import-key-held = provider.{ $id } : une clé est détenue pour cette entrée ; elle fait l'objet d'une question à part
import-key-file =
    provider.{ $id } : sa clé est lue dans { $path }, un chemin qui n'est pas suivi, donc aucune clé n'est écrite
import-key-command =
    provider.{ $id } : sa clé vient d'une commande, que bravebot n'exécute jamais : exportez ce qu'elle affiche sous { $variables }
import-kept = Laissés tels quels, puisque { $file } les définit déjà :
import-named = Non ajoutés, puisqu'un niveau les nomme déjà :
import-named-model = { $model } dans provider.{ $id }, nommé par { $variable }
import-pinned = Non proposés, puisque { $file } les définit pour tous les utilisateurs de cette machine :
import-left-heading = Trouvés dans { $source } et non importés :
import-left-anthropic-api = un réglage de l'API native d'Anthropic, non repris : ajoutez un bloc provider.anthropic qui indique où se trouve la clé
import-left-vertex = Google Vertex AI sans projet Google Cloud, ou par des identifiants Google Cloud, qu'aucun service ici ne joint
import-left-bearer-token =
    une clé d'API Bedrock sans configuration Bedrock par laquelle l'envoyer : activez Bedrock avec une région, ou exportez-la sous le nom AWS_BEARER_TOKEN_BEDROCK
import-left-no-region = Bedrock sans région pour laquelle signer
import-left-sign-in = une connexion qui appartient à opencode
import-left-another-sdk = une entrée qui passe par un SDK autre qu'un SDK compatible OpenAI
import-left-no-endpoint = aucune adresse joignable n'est indiquée ni connue pour cette entrée
import-left-substitution =
    sa clé est construite à partir d'une substitution opencode au milieu d'une valeur plus longue, que bravebot ne fait pas
import-left-elsewhere = désigne une adresse autre que la boucle locale de cette machine, qui n'est pas interrogée
import-left-no-tool-model = tourne là, sans aucun modèle capable d'appeler des outils
import-left-another-host =
    une clé exportée à côté d'une adresse qui lui est propre, non proposée à l'adresse habituelle de ce service : ajoutez un bloc provider qui indique cette adresse et nomme la variable
import-source-environment = votre environnement
import-left-model-word =
    un mot que Claude Code transforme en modèle, ce que bravebot ne sait pas faire pour l'API d'Anthropic : renseignez la clé `model`, ou exportez la clé et relancez bravebot pour qu'il demande quel modèle utiliser
import-question = Importer ceci depuis { $source } ?
import-key-question =
    Écrire la clé de provider.{ $id } dans { $file }, où elle est gardée en clair, pour l'envoyer à { $endpoint } ?
import-key-export =
    provider.{ $id } lit sa clé dans { $variables } : exportez-la avant de lancer bravebot.
import-key-none = provider.{ $id } est écrit sans identifiant.
import-imported = ce que { $source } configure a été importé dans { $file }
import-imported-running = ce que { $source } sert a été importé dans { $file }
import-unset-variable =
    provider.{ $id } dans { $file } lit sa clé dans { $variables }, qui n'est pas définie ici : exportez-la, puis relancez bravebot
import-unset-variable-later =
    provider.{ $id } dans { $file } lit sa clé dans { $variables }, qui n'est pas définie ici : ses modèles répondront une fois qu'elle sera exportée
import-not-written = { $file } n'a pas été écrit : { $problem }
import-not-a-document =
    { $file } ne contient pas de document de réglages, donc rien ne peut y être importé sans perdre ce qu'il contient
import-too-large =
    { $file } dépasse ce que bravebot lit, ou le dépasserait une fois l'import ajouté ; il n'a donc pas été écrit
import-changed =
    { $file } a changé pendant que l'import posait ses questions, il n'a donc pas été écrit : lancez bravebot import-providers pour les reposer
import-needs-a-terminal = import-providers demande confirmation avant d'écrire quoi que ce soit, il lui faut donc un terminal pour poser la question
import-not-while-incognito = un import enregistre des réglages sur le disque, ce qu'une session incognito ne fera pas
import-no-home = il n'y a pas de répertoire personnel où écrire les réglages
import-nothing-found =
    ni Claude Code ni opencode ne configure de service de modèle que bravebot puisse utiliser, et aucun Ollama, LM Studio ou llama-server qui en serve un ne tourne ici
import-nothing-new = il ne reste rien à importer : chaque nom trouvé est déjà défini, ou épinglé
import-takes-nothing-else = import-providers ne prend aucun argument


## Se connecter à un service de modèle, par l'une des façons du programme

auth-forms-heading = bravebot auth prend l'une de ces formes :
auth-needs-a-command = bravebot auth a besoin d'une commande
auth-unknown-command = bravebot auth n'a pas de commande { $command }
auth-unknown-way = aucune façon de se connecter ne s'appelle { $way }
auth-unexpected-argument = { $command } ne prend pas { $argument }
auth-needs-a-terminal =
    bravebot auth login demande par quelle façon se connecter, il lui faut donc un terminal où demander, ou le nom d'une façon
auth-logout-needs-a-way = bravebot auth logout a besoin du nom de la façon dont se déconnecter
auth-ways-heading = Façons de se connecter à un service de modèle :
auth-way-brave = Le service premium de Brave, avec une clé saisie ici et gardée par bravebot
auth-way-bedrock = Un compte AWS, pour Amazon Bedrock
auth-way-import = Un service de modèle de Claude Code, opencode, Ollama, LM Studio ou llama-server, importé dans les réglages
auth-way-gateway = Une clé pour { $services } ou pour une passerelle nommée par un bloc provider des réglages, saisie ici et gardée par bravebot
auth-way-chatgpt = Un compte ChatGPT Plus ou Pro, auquel se connecter dans un navigateur
auth-way-xai = Un abonnement SuperGrok de xAI, auquel se connecter avec un code saisi sur n'importe quel appareil
auth-way-google = Google, pour Gemini sur Vertex AI, auquel se connecter dans un navigateur avec un client OAuth qui vous appartient ou avec la CLI Google Cloud, et un projet nommé ici, sans clé d'API gardée par bravebot
auth-gateway-held = une clé enregistrée pour { $ids }
auth-gateway-held-unreadable = le fichier des clés de passerelle ne peut pas être lu
auth-way-held = { $description } ({ $status })
auth-signed-in = connecté
auth-google-not-while-incognito =
    une session incognito n'écrit rien sur le disque, et se connecter à Google enregistre le projet dans les réglages : lancez bravebot auth login google sans --incognito
auth-google-managed =
    { $path } nomme les passerelles pour tous les utilisateurs de cette machine et aucune n'est google-vertex, donc un projet enregistré dans vos réglages ne serait pas lu
auth-google-needs-a-terminal =
    le projet se tape dans un terminal, donc bravebot auth login google a besoin d'un terminal
auth-google-not-installed =
    la CLI Google Cloud (gcloud) est introuvable : installez-la depuis https://cloud.google.com/sdk/docs/install et relancez bravebot auth login google, ou utilisez une clé d'API Google avec bravebot auth login gateway google-vertex
auth-google-project-question = Projet Google Cloud où l'API Vertex AI est activée, ou rien pour arrêter :
auth-google-project-refused =
    ce n'est pas un identifiant de projet Google Cloud : il contient des lettres, des chiffres, _, ., : et -, et commence par une lettre ou un chiffre ; la CLI Google Cloud n'a pas été lancée et rien n'a été enregistré
auth-google-cannot-record =
    le projet ne peut pas être enregistré, donc la CLI Google Cloud n'a pas été lancée : { $problem }
auth-google-signed-in = connecté à Google avec la CLI Google Cloud
auth-google-already-signed-in = la CLI Google Cloud fournit déjà un jeton d'accès, donc aucun navigateur n'a été ouvert
auth-google-failed =
    la connexion avec la CLI Google Cloud n'a pas abouti, donc rien n'a été enregistré ; relancez bravebot auth login google
auth-google-recorded =
    { $file } nomme désormais { $project } sous provider.google-vertex : les sessions lancées à partir de maintenant atteignent { $host } avec le jeton d'accès de la CLI Google Cloud et sans clé
auth-google-already-recorded =
    google-vertex est déjà configuré par un bloc provider ou une variable et prend le jeton d'accès de la CLI Google Cloud, donc rien n'a été enregistré et une session utilise le projet que cette configuration nomme
auth-google-left =
    google-vertex est déjà configuré par un bloc provider ou une variable, et pas pour prendre le jeton de la CLI Google Cloud, donc il a été laissé tel quel et une session utilise ce que cette configuration nomme
auth-google-not-recorded =
    la connexion a fonctionné, et aucune session ne l'utilise tant qu'un bloc provider ne nomme pas le projet : ajoutez { $entry } à { $file } ({ $problem })
# Dit par bravebot auth login google lorsque le client OAuth de la personne est utilisé. Le client est saisi ici et
# n'est jamais lu depuis un réglage, une variable ou un fichier.
auth-google-client-question = Identifiant de client OAuth qui vous appartient (un client de type Desktop dans votre propre projet Google Cloud) :
auth-google-client-held =
    une connexion Google est enregistrée, faite avec le client OAuth { $id }, et le secret du client gardé avec elle reste
auth-google-client-held-no-secret =
    une connexion Google est enregistrée, faite avec le client OAuth { $id }, qui n'a pas de secret de client
auth-google-client-keep-question = Identifiant de client OAuth à utiliser à la place (un client de type Desktop dans votre propre projet Google Cloud), ou rien pour vous reconnecter avec le client enregistré :
auth-google-file-needs-client =
    la connexion Google enregistrée ne peut pas être lue, donc les sessions n'utilisent pas la CLI Google Cloud tant qu'elle est là : relancez bravebot auth login google et saisissez un identifiant de client OAuth qui vous appartient, ou lancez bravebot auth logout google pour l'oublier
auth-google-secret-question = Secret du client, ou rien si le client n'en a pas (non affiché pendant la saisie) :
auth-google-secret-not-read = le secret du client n'a pas pu être lu depuis le terminal : { $error }
auth-google-client-id-refused =
    ce n'est pas un identifiant de client OAuth : c'est un seul mot d'au plus 256 caractères imprimables ; rien n'a été démarré et rien n'a été enregistré
auth-google-client-secret-refused =
    ce n'est pas un secret de client : c'est un seul mot d'au plus 256 caractères imprimables ; rien n'a été démarré et rien n'a été enregistré
auth-google-no-client-no-cli =
    aucun identifiant de client n'a été donné et la CLI Google Cloud (gcloud) est introuvable : se connecter avec bravebot demande un identifiant de client OAuth qui vous appartient, un client Desktop créé dans votre propre projet Google Cloud, ou la CLI Google Cloud depuis https://cloud.google.com/sdk/docs/install ; une clé d'API Google avec bravebot auth login gateway google-vertex est l'autre voie
auth-google-open-this = Ouvrez cette adresse dans un navigateur pour vous connecter à Google :
auth-google-own-signed-in = connecté à Google avec le client OAuth que vous avez donné ; le jeton d'accès expire le { $expires }. La connexion et le client sont enregistrés dans { $path }
auth-google-own-already-recorded =
    google-vertex est déjà configuré par un bloc provider ou une variable qui prend le jeton d'accès de la CLI Google Cloud, donc rien n'a été enregistré et une session utilise le projet que cette configuration nomme
auth-google-own-failed-no-code =
    le navigateur n'a renvoyé aucun code d'autorisation, donc la connexion s'est arrêtée et rien n'a été enregistré ; lancez bravebot auth login google pour réessayer
auth-google-own-failed-exchange = la connexion n'a pas pu aboutir : { $reason } ; rien n'a été enregistré
auth-google-own-failed-no-scope =
    la connexion n'a pas autorisé le périmètre Vertex AI, donc rien n'a été enregistré ; lancez bravebot auth login google et autorisez-le
auth-google-own-failed-no-refresh-token =
    Google n'a renvoyé aucun jeton de renouvellement, donc la connexion ne pourrait pas être renouvelée et rien n'a été enregistré ; lancez bravebot auth login google pour réessayer
auth-google-own-failed-clock =
    l'horloge de cet ordinateur est réglée avant 1970, donc la connexion ne peut pas savoir quand le jeton d'accès expire et rien n'a été enregistré ; réglez l'horloge, puis lancez bravebot auth login google pour réessayer
google-account-nowhere = il n'y a nulle part où garder une connexion Google : { $detail }
google-account-unusable =
    la connexion Google enregistrée n'a pas pu être lue : { $detail } ; lancez bravebot auth login google pour vous reconnecter, ou bravebot auth logout google pour l'oublier
google-account-malformed =
    la connexion Google enregistrée est inutilisable : { $defect } ; lancez bravebot auth login google pour vous reconnecter, ou bravebot auth logout google pour l'oublier
google-account-unwritable = la connexion Google n'a pas pu être enregistrée : { $detail } ; rien n'a été modifié
google-account-forgotten =
    la connexion Google enregistrée et le client OAuth gardé avec elle ont été oubliés. Cela supprime la copie gardée ici et ne met fin à rien chez Google
auth-which-way = Laquelle ? Tapez son numéro ou son nom, ou rien pour arrêter :
auth-not-a-listed-way = { $answer } n'est pas l'une des façons listées
auth-no-aws-account =
    aucun compte AWS n'est configuré pour Bedrock : définissez { $region } et un modèle dans l'une des variables { $tiers }, ou lancez bravebot auth login import si Claude Code ou opencode en utilise un
bedrock-no-tier-model =
    Bedrock est activé, mais aucun modèle n'est configuré pour lui : définissez un modèle dans l'une des variables { $tiers }, ou lancez bravebot auth login import si Claude Code ou opencode en utilise un
auth-bedrock-off =
    { $switch } a une autre valeur que 1, ce qui désactive Bedrock, et aucun bloc provider amazon-bedrock ne nomme de compte AWS
auth-bedrock-pinned-off =
    { $path } donne à { $switch } une autre valeur que 1 pour tous les utilisateurs de cette machine, ce qui désactive Bedrock, et aucun bloc provider amazon-bedrock ne nomme de compte AWS
auth-bedrock-recorded = { $file } définit désormais { $switch }=1 : une session utilise Bedrock sans qu'il soit exporté
auth-bedrock-not-recorded =
    { $switch }=1 n'a pas été enregistré, il faut donc toujours l'exporter pour qu'une session utilise Bedrock : { $problem }
auth-bedrock-not-recorded-incognito =
    une session incognito n'enregistre rien, il faut donc toujours exporter { $switch }=1 pour qu'une session utilise Bedrock
auth-bedrock-overruled =
    un fichier de réglages donne à { $switch } une autre valeur que 1 : une session n'utilise Bedrock que là où { $switch }=1 est exporté
auth-bedrock-left =
    { $file } nomme déjà { $switch }, il a donc été laissé tel quel : une session n'utilise Bedrock que là où { $switch }=1 est exporté ou défini par les réglages d'un projet
auth-bedrock-env-not-a-block = env dans { $file } n'est pas un bloc de noms, il a donc été laissé tel quel
auth-bedrock-settings-changed = { $file } a changé pendant son écriture, il a donc été laissé tel quel
auth-aws-profile-signed-in = le profil AWS { $profile } est connecté
auth-aws-default-signed-in = le profil AWS par défaut est connecté
auth-aws-profile-failed = le profil AWS { $profile } n'est pas connecté : { $failure }
auth-aws-default-failed = le profil AWS par défaut n'est pas connecté : { $failure }
auth-aws-still-signed-out =
    aws sso login a terminé, et le profil ne donne toujours aucun identifiant pour signer une requête
auth-logout-bedrock =
    bravebot ne garde aucune session AWS : c'est l'AWS CLI qui la garde, et aws sso logout y met fin
auth-logout-import =
    un import ne garde aucun identifiant : il a écrit des entrées dans le fichier de réglages, et les y retirer l'annule
auth-gateway-key-argument =
    une clé n'est jamais un argument de la ligne de commande, que d'autres programmes peuvent lire et que le shell garde : lancez bravebot auth login gateway { $id } et tapez la clé quand elle est demandée
auth-gateway-extra-word =
    { $command } prend un identifiant et rien après : un mot à cet endroit n'est pas répété, car ce peut être une clé
auth-gateway-not-while-incognito =
    une session incognito n'écrit rien sur le disque, et enregistrer une clé est une écriture : lancez bravebot auth login gateway sans --incognito
auth-gateway-none-configured =
    { $path } nomme les passerelles de tous les utilisateurs de cette machine et n'en nomme aucune : il n'y a donc aucune passerelle pour laquelle enregistrer une clé
auth-gateway-not-configured = ce n'est pas l'id d'une passerelle pour laquelle une clé peut être enregistrée ; ce sont { $ids }
auth-gateway-not-configured-managed =
    ce n'est pas l'id de l'une des passerelles que { $path } nomme pour tous les utilisateurs de cette machine, qui sont les seules pour lesquelles une clé peut être enregistrée ; ce sont { $ids }
auth-gateway-needs-a-terminal =
    une clé de passerelle se tape dans un terminal sans rien afficher, donc bravebot auth login gateway a besoin d'un terminal
auth-gateway-no-home = il n'y a pas de répertoire personnel où enregistrer la clé
auth-gateway-keys-unreadable =
    { $path } n'est pas un fichier de clés écrit par bravebot, il a donc été laissé tel quel et rien n'a changé
auth-gateways-heading = Services pour lesquels une clé peut être enregistrée :
auth-gateways-heading-managed =
    Les passerelles que { $path } nomme pour tous les utilisateurs de cette machine, qui sont les seules pour lesquelles une clé peut être enregistrée :
auth-gateway-key-stored = une clé enregistrée
auth-service-google-vertex = Gemini sur Google Vertex AI
auth-vertex-project-question = Projet Google Cloud à utiliser, ou rien pour le mode express, qui n'a besoin que d'une clé :
auth-vertex-location-question = Emplacement, par exemple us-central1, ou rien pour global :
auth-vertex-project-refused =
    ce n'est pas un identifiant de projet Google Cloud : il contient des lettres, des chiffres, _, ., : et -, et commence par une lettre ou un chiffre ; rien n'a été enregistré
auth-vertex-location-refused =
    ce n'est pas un emplacement : il contient des minuscules, des chiffres et - ; rien n'a été enregistré
auth-which-gateway = Laquelle ? Tapez son numéro ou son identifiant, ou rien pour arrêter :
auth-not-a-listed-gateway = { $answer } n'est pas l'une des passerelles listées
auth-gateway-key-held = Une clé est déjà enregistrée pour { $id }.
auth-gateway-key-held-unrecorded =
    Une clé est déjà enregistrée pour { $id }, et aucun bloc provider ne le nomme : aucune session ne l'envoie. Répondre non la garde et enregistre le bloc dans les réglages.
auth-gateway-replace = La remplacer ?
auth-gateway-key-question = Clé pour { $id }, envoyée à { $host } (non affichée pendant la saisie) :
auth-gateway-nothing-stored = rien n'a été enregistré
auth-gateway-not-read = la clé n'a pas pu être lue depuis le terminal : { $error }
auth-gateway-not-stored = la clé n'a pas été enregistrée : { $path } : { $error }
auth-gateway-stored =
    la clé pour { $id } est enregistrée dans { $path }, et les sessions démarrées à partir de maintenant l'envoient à { $host }
auth-gateway-recorded =
    { $file } nomme désormais { $id } sous provider : les sessions démarrées à partir de maintenant envoient la clé enregistrée pour lui à { $host }
auth-gateway-stored-from-environment =
    la clé pour { $id } est enregistrée dans { $path }. Aucun bloc provider ne nomme { $id } ; l'environnement le configure, et une session lit { $variable } avant la clé enregistrée, donc elle envoie la clé enregistrée à { $host } seulement tant que { $variable } n'est pas exportée et que { $project } ou le bloc env des réglages nomme le service
auth-gateway-stored-and-recorded =
    la clé pour { $id } est enregistrée dans { $path }, et { $file } nomme désormais { $id } sous provider : les sessions démarrées à partir de maintenant l'envoient à { $host }
auth-gateway-cannot-record =
    une clé pour { $id } n'est envoyée que lorsqu'un bloc provider nomme { $id }, et aucun ne peut être enregistré : aucune clé n'a donc été demandée : { $problem }
auth-gateway-not-recorded =
    la clé pour { $id } est enregistrée, et aucune session ne l'envoie tant qu'un bloc provider ne nomme pas { $id } : ajoutez { $entry } à { $file } ({ $problem })
auth-gateway-entry-not-a-service =
    { $file } contient un provider qui n'est pas un bloc d'entrées, ou une entrée pour { $id } qui ne configure aucun service
auth-gateway-variable-wins =
    { $variable } est définie, et tant qu'elle l'est, une session envoie sa valeur au lieu de la clé enregistrée
auth-logout-gateway-none = aucune clé de passerelle n'est enregistrée
auth-logout-gateway-which =
    des clés sont enregistrées pour { $ids } : nommez celle à oublier, comme bravebot auth logout gateway <id>
auth-logout-gateway-not-stored = aucune clé n'est enregistrée pour { $id } ; des clés sont enregistrées pour { $ids }
auth-logout-gateway-not-written = la clé n'a pas été oubliée : { $path } : { $error }
auth-logout-gateway-forgotten =
    la clé pour { $id } est oubliée ici, et fonctionne encore chez { $host } jusqu'à sa révocation là-bas
auth-logout-gateway-forgotten-elsewhere =
    la clé pour { $id } est oubliée ici, et fonctionne encore auprès du service qui l'a émise jusqu'à sa révocation là-bas

auth-status-signed-in = connecté : { $detail }
auth-status-not-signed-in = non connecté : { $detail }
auth-status-unusable = inutilisable : { $detail }
auth-status-none-usable = aucune connexion n'est utilisable
auth-status-not-all-usable = une connexion demandée n'est pas utilisable
auth-status-brave-held = une clé premium est enregistrée et n'est envoyée qu'au service premium de Brave
auth-status-brave-none = aucune clé premium n'est enregistrée ; lancez bravebot auth login brave
auth-status-brave-nowhere = cette machine n'a nulle part où garder une clé, donc aucune n'est enregistrée
auth-logout-google-removed =
    { $file } ne nomme plus de projet google-vertex, donc les sessions n'utilisent plus le jeton d'accès de la CLI Google Cloud ; la connexion de la CLI fonctionne encore tant qu'elle n'est pas terminée avec gcloud auth application-default revoke
auth-logout-google-nothing =
    aucun bloc google-vertex enregistré par bravebot auth login google n'est là, donc rien n'a été retiré ; la connexion de la CLI Google Cloud n'est pas terminée ici, et gcloud auth application-default revoke la termine
auth-logout-google-not-ours =
    le bloc google-vertex de { $file } n'est pas celui qu'écrit bravebot auth login google, il a donc été laissé tel quel ; la connexion de la CLI Google Cloud n'est pas terminée ici, et gcloud auth application-default revoke la termine
auth-logout-google-key-stored =
    une clé est enregistrée pour google-vertex et le bloc est l'endroit où une session l'envoie, donc le bloc a été laissé tel quel ; bravebot auth logout gateway google-vertex oublie la clé
auth-logout-google-revoke-question =
    Terminer aussi la connexion de la CLI Google Cloud ? Tous les programmes de cette machine qui utilisent ses identifiants par défaut de l'application cessent de fonctionner tant que gcloud auth application-default login n'est pas relancé.
auth-logout-google-revoked =
    les identifiants par défaut de l'application de la CLI Google Cloud ont été révoqués ; bravebot auth login google permet de se reconnecter
auth-logout-google-revoke-declined =
    la connexion de la CLI Google Cloud a été laissée en place
auth-logout-google-revoke-failed =
    gcloud auth application-default revoke n'a pas abouti, donc la connexion de la CLI Google Cloud peut encore être en place ; lancez bravebot auth status google pour vérifier
auth-status-import = bravebot auth login import écrit des réglages et ne garde aucune connexion, donc il n'y a rien à demander : nommez brave, bedrock, gateway, chatgpt, xai ou google
auth-status-gateway-none = aucune clé de passerelle n'est enregistrée ; lancez bravebot auth login gateway
auth-status-gateway-none-stored = aucune clé n'est enregistrée pour { $id } ; lancez bravebot auth login gateway { $id }
auth-status-gateway-unrecorded =
    une clé est enregistrée pour { $id } et aucun bloc provider ne le nomme : aucune session ne l'envoie ; lancez bravebot auth login gateway { $id } pour enregistrer le bloc
# L'instant est celui où le jeton d'accès expire, écrit sous la forme 2026-10-22T21:05:27Z. Le jeton
# est remplacé à sa prochaine utilisation, donc un instant passé reste une connexion active.
auth-status-chatgpt-expires = le jeton d'accès expire le { $expires }
auth-status-chatgpt-none = aucune connexion ChatGPT n'est enregistrée ; lancez bravebot auth login chatgpt
auth-status-chatgpt-nowhere = cette machine n'a nulle part où garder une connexion, donc aucune n'est enregistrée
# L'instant est celui où le jeton d'accès expire, comme pour ChatGPT. Le jeton est remplacé à sa prochaine
# utilisation, donc un instant passé reste connecté.
auth-status-xai-expires = le jeton d'accès expire le { $expires } et n'est envoyé qu'à api.x.ai, et le jeton d'actualisation n'est envoyé qu'à auth.x.ai
auth-status-xai-none = aucune connexion xAI n'est enregistrée ; lancez bravebot auth login xai
auth-status-xai-nowhere = cette machine n'a nulle part où garder une connexion, donc aucune n'est enregistrée
auth-status-bedrock-good = la session AWS fournit des identifiants pour signer une requête


## Déclarer un serveur MCP, et l'approuver

# Les quatre suivantes sont des phrases fixes, car une ligne de `auth status` ne porte aucun texte
# choisi par l'AWS CLI : ses messages d'erreur nomment des comptes et des rôles, et sa liste de
# profils peut contenir un identifiant de compte.
auth-status-bedrock-lapsed = la session AWS a expiré : lancez `bravebot auth login bedrock`
auth-status-bedrock-no-profile = l'AWS CLI n'a aucun profil de ce nom : nommez-en un qu'elle connaît dans les réglages
auth-status-bedrock-no-cli = l'AWS CLI n'est pas installée, et les identifiants Bedrock viennent d'elle
auth-status-bedrock-undecodable = l'AWS CLI a répondu par quelque chose qui n'est pas un identifiant
auth-status-google-good = la CLI Google Cloud donne un jeton d'accès, qu'une session envoie à l'hôte Vertex AI du projet que google-vertex nomme et à aucun autre hôte
auth-status-google-no-project = aucun bloc google-vertex ne nomme de projet auquel la CLI Google Cloud puisse se connecter ; lancez bravebot auth login google
auth-status-google-lapsed = la CLI Google Cloud ne donne aucun jeton d'accès ; lancez bravebot auth login google
auth-status-google-no-cli = la CLI Google Cloud (gcloud) n'est pas installée, et le jeton d'accès du projet vient d'elle
auth-status-google-timed-out = la CLI Google Cloud n'a pas répondu à temps
chatgpt-not-while-incognito = se connecter enregistre un jeton sur le disque, ce qu'une session incognito ne fera pas
chatgpt-needs-a-terminal =
    se connecter à ChatGPT affiche une adresse à ouvrir et attend le navigateur, donc bravebot auth login chatgpt a besoin d'un terminal sur la sortie d'erreur standard
chatgpt-held-needs-a-terminal =
    une connexion ChatGPT est déjà enregistrée et la remplacer demande une réponse, donc bravebot auth login chatgpt a besoin d'un terminal sur l'entrée standard
chatgpt-name-is-a-gateway =
    un bloc provider nommé chatgpt est une passerelle, et un même nom ne peut pas choisir deux services : renommez le bloc, puis relancez bravebot auth login chatgpt
chatgpt-held = Une connexion ChatGPT est déjà enregistrée.
# À côté de la façon, dans la liste des façons, quand le fichier où est gardée une connexion ne peut
# pas être lu.
chatgpt-held-unusable = une connexion enregistrée ne peut pas être lue
chatgpt-replace = La remplacer ?
chatgpt-open-this = Ouvrez cette adresse dans un navigateur pour vous connecter à ChatGPT :
chatgpt-waiting = En attente du navigateur sur 127.0.0.1, port { $port }. Un navigateur sur une autre machine ne l'atteint que par un port redirigé.
chatgpt-stored = connecté à ChatGPT ; le jeton d'accès expire le { $expires }. La connexion est enregistrée dans { $path }
chatgpt-use-by-name = Nommez l'un des modèles du compte, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model chatgpt/<modèle>`. Une fois une session ouverte, /model les liste. Lancé seul, dans un terminal hors d'une session incognito, bravebot demande lequel utiliser quand le compte liste ses modèles.
xai-use-by-name = Nommez l'un des modèles du compte, comme dans `bravebot -i "<invite>" --model xai/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`. Une fois une session ouverte, /model les liste. Lancé seul, dans un terminal hors d'une session incognito, bravebot demande lequel utiliser quand le compte liste ses modèles.
accounts-use-by-name = Nommez l'un des modèles des comptes, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`. Une fois une session ouverte, /model les liste. Lancé seul, dans un terminal hors d'une session incognito, bravebot demande lequel utiliser quand un compte liste ses modèles.
# Ce que la commande dit une fois la connexion enregistrée quand la liste du compte ne contient aucun
# modèle, n'a pas pu être obtenue, ou a été refusée par un code qui désigne le compte. La connexion est
# enregistrée dans chaque cas. Des deux messages pour une liste qui n'a pas pu être obtenue, le second
# concerne un compte dont le sélecteur propose la liste intégrée à la place.
chatgpt-reaches-no-model = Ce compte ChatGPT n'atteint aucun modèle avec bravebot, donc /model n'en propose aucun. La connexion reste enregistrée.
chatgpt-listing-unreadable = Les modèles du compte n'ont pas pu être listés. Nommez-en un, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model chatgpt/<modèle>`
chatgpt-listing-compiled = Les modèles du compte n'ont pas pu être listés, et, une fois une session ouverte, /model propose une liste intégrée qui peut nommer un modèle que le compte ne peut pas utiliser. Nommez-en un, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model chatgpt/<modèle>`
chatgpt-listing-refused = Les modèles du compte n'ont pas pu être listés : { $refusal }
chatgpt-forgotten =
    connexion ChatGPT enregistrée oubliée. Elle reste valide chez OpenAI tant qu'on n'y met pas fin : déconnectez-vous de ChatGPT, ou retirez l'accès de bravebot dans les réglages du compte
chatgpt-nothing-to-forget = aucune connexion ChatGPT n'est enregistrée
# Pourquoi la connexion s'est arrêtée. Chacune est choisie d'après l'étape qui a échoué et, pour une
# requête échouée, d'après la classe de son statut. Aucune ne répète ce que le navigateur, OpenAI ou
# un fichier de réglages a dit.
chatgpt-failed-listener =
    impossible d'attendre le navigateur sur l'adresse de boucle locale, donc aucun navigateur n'a été ouvert et rien n'a été modifié
chatgpt-failed-timed-out =
    le navigateur n'est pas revenu à bravebot à temps, donc la connexion s'est arrêtée et rien n'a été enregistré ; un navigateur sur une autre machine n'atteint le port de boucle locale de celle-ci que si le port nommé ci-dessus lui est redirigé
chatgpt-failed-cancelled = la connexion a été annulée, donc rien n'a été enregistré
chatgpt-failed-no-code =
    le navigateur n'a renvoyé aucun code d'autorisation, donc la connexion s'est arrêtée et rien n'a été enregistré ; lancez bravebot auth login chatgpt pour réessayer
chatgpt-failed-no-client =
    le navigateur n'a renvoyé aucun client utilisable pour bravebot, donc la connexion s'est arrêtée et rien n'a été enregistré ; lancez bravebot auth login chatgpt pour réessayer
chatgpt-failed-client-changed =
    le navigateur a renvoyé un autre client que celui qui est enregistré, donc la connexion s'est arrêtée et rien n'a été modifié ; lancez bravebot auth logout chatgpt, puis reconnectez-vous
chatgpt-failed-no-use-scope =
    la connexion n'a pas permis à bravebot d'utiliser les jetons de l'abonnement, donc rien n'a été enregistré ; lancez bravebot auth login chatgpt et autorisez-le, ou utilisez une clé d'API avec la passerelle openai
chatgpt-failed-id-token =
    le jeton d'identité renvoyé par le serveur d'autorisation n'a pas pu être vérifié, donc la connexion s'est arrêtée et rien n'a été enregistré ; lancez bravebot auth login chatgpt pour réessayer
chatgpt-failed-clock =
    l'horloge de cet ordinateur est réglée avant 1970, donc la connexion ne peut pas savoir quand le jeton d'identité expire et rien n'a été enregistré ; réglez l'horloge, puis lancez bravebot auth login chatgpt pour réessayer
chatgpt-failed-key-set = les clés qui vérifient la connexion n'ont pas pu être obtenues : { $reason } ; rien n'a été enregistré
chatgpt-failed-exchange = la connexion n'a pas pu aboutir : { $reason } ; rien n'a été enregistré
chatgpt-class-refused = le serveur d'autorisation a refusé la requête
chatgpt-class-rate-limited = le serveur d'autorisation limite les requêtes ; réessayez plus tard
chatgpt-class-unavailable = le serveur d'autorisation est indisponible ; réessayez plus tard
chatgpt-class-incomplete = la réponse du serveur d'autorisation était incomplète
chatgpt-class-transport = le serveur d'autorisation n'a pas pu être joint
# Le détail est un chemin et ce que le système d'exploitation en a dit.
chatgpt-account-nowhere = il n'y a nulle part où garder une connexion ChatGPT : { $detail }
chatgpt-account-unusable =
    la connexion ChatGPT enregistrée n'a pas pu être lue : { $detail } ; lancez bravebot auth login chatgpt pour vous reconnecter, ou bravebot auth logout chatgpt pour l'oublier
chatgpt-account-malformed =
    la connexion ChatGPT enregistrée est inutilisable : { $defect } ; lancez bravebot auth login chatgpt pour vous reconnecter, ou bravebot auth logout chatgpt pour l'oublier
chatgpt-account-unwritable = la connexion ChatGPT n'a pas pu être enregistrée : { $detail } ; rien n'a été modifié
# Dit une fois, dans le tour qui a renouvelé la connexion, quand le fichier n'a pas pu recevoir le
# renouvellement. Aucun chemin n'y figure et rien de ce que le fichier ou le système a dit n'y est repris.
chatgpt-renewal-unwritten = la connexion ChatGPT a été renouvelée sans pouvoir être enregistrée, elle ne dure donc que jusqu'à la fin de bravebot ; vérifiez que le dossier où elle est conservée a de la place et accepte l'écriture, et si le prochain démarrage indique que la connexion a pris fin, lancez bravebot auth login chatgpt
chatgpt-defect-empty = le fichier ne contient rien, ce que laisse une écriture interrompue
chatgpt-defect-not-json = le fichier n'est pas du JSON valide
chatgpt-defect-other-version = il a été écrit par une autre version, et cette version lit la version 1
chatgpt-defect-missing-field = un champ manque ou est vide
chatgpt-defect-no-expiry = il n'a pas d'expiration
# Les deux pages que le navigateur affiche : après son retour vers bravebot, et pour toute autre
# requête sur le port. Elles sont affichées dans le navigateur, pas dans le terminal.
chatgpt-page-done = Vous pouvez fermer cet onglet et revenir à bravebot, qui dit si la connexion a réussi.
chatgpt-page-not-found = Introuvable.

## Se connecter au service premium de Brave

brave-not-while-incognito = une clé premium est gardée sur le disque, ce qu'une session incognito ne fera pas
brave-needs-a-terminal = bravebot auth login brave demande la clé sans l'afficher, donc il lui faut un terminal pour la demander
brave-no-home = il n'y a nulle part où garder une clé : ni BRAVEBOT_HOME ni le répertoire du profil n'en nomme un
brave-key-unreadable = le fichier de la clé premium { $path } ne peut pas être lu, donc il est laissé tel quel ; supprimez-le pour enregistrer une clé de nouveau
brave-key-held = une clé premium est déjà enregistrée
brave-replace = La remplacer ?
brave-key-question = Clé premium de Brave (rien ne s'affiche pendant la saisie) :
brave-nothing-stored = aucune clé n'a été saisie, donc rien n'a été enregistré
brave-not-read = la clé n'a pas pu être lue : { $error }
brave-not-stored = la clé n'a pas pu être enregistrée dans { $path } : { $error }
brave-stored = clé premium enregistrée dans { $path } ; les requêtes premium l'utiliseront désormais
brave-forgotten = clé premium enregistrée oubliée ; elle fonctionne encore auprès du service premium de Brave tant qu'elle n'y est pas révoquée
brave-nothing-to-forget = aucune clé premium n'est enregistrée
brave-not-forgotten = la clé premium enregistrée dans { $path } n'a pas pu être supprimée : { $error }
doctor-brave-key = clé premium

## Se connecter à xAI avec un abonnement SuperGrok

xai-not-while-incognito = se connecter enregistre un jeton sur le disque, ce qu'une session incognito ne fera pas
xai-needs-a-terminal =
    se connecter à xAI affiche une adresse et un code et attend qu'ils soient utilisés, donc bravebot auth login xai a besoin d'un terminal sur la sortie d'erreur standard
xai-name-is-a-gateway =
    un bloc provider nommé xai est une passerelle, et un même nom ne peut pas choisir deux services : renommez le bloc, puis relancez bravebot auth login xai
xai-held-unusable = une connexion enregistrée ne peut pas être lue
# Dit sur la ligne Google de la liste lorsque google-account.json ne peut pas être lu, ce dont un tour ne se
# rabat pas sur la CLI Google Cloud.
google-held-unusable = une connexion enregistrée ne peut pas être lue
xai-open-this = Ouvrez cette adresse sur n'importe quel appareil pour vous connecter à xAI :
xai-enter-code = Le code à saisir, si la page en demande un : { $code }
xai-waiting =
    { $minutes ->
        [one] En attente de l'utilisation du code. Il cesse de fonctionner dans environ 1 minute.
       *[other] En attente de l'utilisation du code. Il cesse de fonctionner dans environ { $minutes } minutes.
    }
xai-stored = connecté à xAI ; le jeton d'accès expire le { $expires }. La connexion est enregistrée dans { $path }
xai-forgotten =
    la connexion xAI enregistrée est oubliée. Cela retire la copie conservée ici et ne met fin à rien chez xAI
xai-nothing-to-forget = aucune connexion xAI n'est enregistrée
xai-failed-access-denied =
    xAI a refusé l'accès, donc rien n'a été enregistré ; lancez bravebot auth login xai pour réessayer
xai-failed-authorization-denied =
    xAI a refusé l'autorisation, donc rien n'a été enregistré ; lancez bravebot auth login xai pour réessayer
xai-failed-expired =
    le code a cessé de fonctionner avant d'être utilisé, donc rien n'a été enregistré ; lancez bravebot auth login xai pour réessayer
xai-failed-timed-out =
    le code n'a pas été utilisé pendant le temps où bravebot en attend un, donc la connexion s'est arrêtée et rien n'a été enregistré ; lancez bravebot auth login xai pour réessayer
xai-failed-cancelled = la connexion a été annulée, donc rien n'a été enregistré
xai-failed-code = xAI n'a pas donné de code pour se connecter : { $reason } ; rien n'a été enregistré
xai-failed-exchange = la connexion n'a pas pu être terminée : { $reason } ; rien n'a été enregistré
xai-failed-clock =
    l'horloge de cet ordinateur est réglée avant 1970, donc la connexion ne peut pas dire quand le code cesse de fonctionner et rien n'a été enregistré ; réglez l'horloge, puis lancez bravebot auth login xai pour réessayer
xai-class-refused = xAI a refusé la requête
xai-class-rate-limited = xAI limite les requêtes ; réessayez plus tard
xai-class-unavailable = xAI est indisponible ; réessayez plus tard
xai-class-incomplete = la réponse de xAI n'a pas pu être lue
xai-class-transport = xAI n'a pas pu être joint
# Le détail est un chemin et ce que le système d'exploitation en a dit.
xai-account-nowhere = il n'y a nulle part où garder une connexion xAI : { $detail }
xai-account-unusable =
    la connexion xAI enregistrée n'a pas pu être lue : { $detail } ; lancez bravebot auth login xai pour vous reconnecter, ou bravebot auth logout xai pour l'oublier
xai-account-malformed =
    la connexion xAI enregistrée est inutilisable : { $defect } ; lancez bravebot auth login xai pour vous reconnecter, ou bravebot auth logout xai pour l'oublier
xai-account-unwritable = la connexion xAI n'a pas pu être enregistrée : { $detail } ; rien n'a été modifié
xai-defect-empty = le fichier ne contient rien, ce que laisse une écriture interrompue
xai-defect-not-json = le fichier n'est pas du JSON valide
xai-defect-other-version = il a été écrit par une autre version, et cette version lit la version 1
xai-defect-missing-field = un champ manque ou est vide
xai-defect-no-expiry = il n'a pas d'expiration
xai-not-signed-in = pas connecté à xAI. Lancez `bravebot auth login xai` pour vous connecter
xai-ended = la connexion xAI a pris fin. Lancez `bravebot auth login xai` pour vous reconnecter
xai-renewal-failed = la connexion xAI n'a pas pu être renouvelée : { $reason }
xai-renewal-unwritten = la connexion xAI a été renouvelée sans pouvoir être enregistrée, elle ne dure donc que jusqu'à la fin de bravebot ; vérifiez que le dossier où elle est conservée a de la place et accepte l'écriture, et si le prochain démarrage indique que la connexion a pris fin, lancez bravebot auth login xai
xai-unusable = la connexion xAI enregistrée n'a pas pu être lue. Lancez `bravebot auth status xai` pour savoir pourquoi
xai-token-refused = xAI a refusé le jeton d'accès de la connexion xAI, et un nouveau aussi. Lancez `bravebot auth login xai` pour vous reconnecter
# Dit quand l'hôte de service a refusé une requête par un 403 après le remplacement du jeton d'accès. Un premier
# 403 est la façon dont il a refusé un jeton qu'il n'a pas pu valider, donc un nouveau jeton est demandé d'abord.
# Aucun refus pour une offre n'a été observé. Aucune commande n'est nommée, car se reconnecter ne change pas un
# refus qu'un nouveau jeton n'a pas changé, et rien de ce que l'hôte a écrit n'est cité.
xai-not-permitted = xAI a refusé la requête pour ce compte, et se reconnecter n'y changera rien. Vérifiez l'offre chez xAI, ou choisissez un autre modèle
# Ce que la commande dit une fois la connexion enregistrée. La première est pour un démarrage qui demanderait
# lequel des modèles du compte utiliser, et invite à lancer bravebot ; la seconde est pour un démarrage qui
# ne le demanderait pas pour le compte, parce qu'un service de la personne est configuré, dont un démarrage
# demande les modèles à la place, ou qu'un modèle est déjà en vigueur.
xai-use-by-asking = Lancez bravebot pour qu'il demande lequel des modèles du compte utiliser, ou nommez-en un, comme dans `bravebot -i "<invite>" --model xai/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`. Une fois une session ouverte, /model les liste.
xai-use-by-naming = Nommez l'un des modèles du compte, comme dans `bravebot -i "<invite>" --model xai/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`. Une fois une session ouverte, /model les liste.
# Ce qu'un compte xAI qui n'a donné aucune ligne dit au démarrage, sous la première ligne du refus ou au-dessus
# des lignes qu'un autre compte a données. Une connexion terminée dit xai-ended.
xai-start-listing-unreadable = Les modèles du compte xAI n'ont pas pu être listés, donc aucun n'est proposé au choix. Nommez-en un, comme dans `bravebot -i "<invite>" --model xai/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`
xai-start-reaches-no-model = Ce compte xAI ne liste aucun modèle que bravebot propose, donc /model n'en propose aucun. La connexion reste enregistrée.

## Choisir l'un des modèles des comptes connectés à un démarrage que rien ne sert

# Dit au-dessus des lignes numérotées à un démarrage où une connexion ChatGPT est enregistrée, où le modèle en
# vigueur est l'un de ceux de Brave et où le compte liste des modèles.
chatgpt-start-heading = Une connexion ChatGPT est enregistrée, et le compte propose ces modèles :
# De même quand une connexion xAI est enregistrée, et quand les deux le sont et listent toutes deux des modèles.
xai-start-heading = Une connexion xAI est enregistrée, et le compte propose ces modèles :
accounts-start-heading = Une connexion ChatGPT et une connexion xAI sont enregistrées, et les comptes proposent ces modèles :
# Une ligne : le nom que le service affiche et le nom à donner à --model. Les deux sont du texte du service.
account-start-row = { $name } ({ $key })
account-start-question = Lequel bravebot utilisera-t-il ? Tapez son numéro, ou rien pour arrêter :
# Dit une fois le choix enregistré. Le nom est du texte du service.
account-start-chosen = { $name } sera utilisé. Il est retenu pour le prochain démarrage, et /model le change.
# Dit à la place quand ce que le démarrage relit n'est pas le choix : le nom n'est pas conservé ou l'écriture
# a échoué. Le démarrage est alors refusé comme quand rien n'est choisi.
account-start-not-remembered = Impossible de retenir { $name }, donc aucun modèle n'est choisi.
mcp-forms-heading = bravebot mcp prend l'une de ces formes :
mcp-forms-result-shapes = bravebot mcp add ne peut pas déclarer result_shapes. Pour lire les résultats d'un outil selon une forme (nombres dans un intervalle, mots d'une liste, identifiants), écrivez vous-même « result_shapes » pour ce serveur dans mcp.json, puis approuvez de nouveau le serveur.
mcp-needs-a-command = bravebot mcp a besoin d'une commande
mcp-unknown-command = bravebot mcp n'a pas de commande { $command }
mcp-needs-an-alias = { $command } a besoin de l'alias d'un serveur
mcp-unexpected-argument = { $command } ne prend pas { $argument }
mcp-add-stray-argument =
    le mot { $position } après add n'est pas une option, et n'est pas répété car il peut être une
    valeur : -e prend les mots jusqu'à l'option suivante, --dir, --http et -s un chacun, et -- prend
    le reste
mcp-scope-needs-a-value = -s a besoin d'une portée : local, project ou user
mcp-not-a-scope = { $scope } n'est pas une portée : -s prend local, project ou user
mcp-not-a-scope-unshown =
    le mot après -s n'est pas une portée, et n'est pas répété car il peut être une valeur : -s prend
    local, project ou user
mcp-two-scopes = -s est donné deux fois, et une demande est écrite dans un seul fichier
mcp-not-an-alias =
    { $alias } ne peut pas nommer un serveur : un alias est fait de lettres, de chiffres, de - et
    de _, commence par une lettre ou un chiffre, et fait au plus 64 caractères
mcp-not-an-alias-unshown =
    le mot { $position } après add ne peut pas nommer un serveur, et n'est pas répété car il peut
    être une valeur : un alias est fait de lettres, de chiffres, de - et de _, commence par une
    lettre ou un chiffre, et fait au plus 64 caractères
mcp-needs-a-transport = add a besoin de -- <programme> [arguments...] ou de --http <url>
mcp-two-transports = add prend un programme après -- ou --http, pas les deux
mcp-stdio-needs-a-program =
    un programme et ses arguments viennent après un -- seul, comme dans -- npx -y weather-mcp
mcp-http-needs-a-url = --http a besoin d'une url
mcp-bearer-env-needs-a-name = --bearer-env nécessite le nom d'une variable d'environnement
mcp-header-env-needs-a-pair = --header-env nécessite <EN_TÊTE>=<VARIABLE_D_ENVIRONNEMENT>
mcp-env-needs-a-name =
    -e a besoin de NOM=valeur, ou du nom d'une variable lue dans votre environnement
mcp-env-after-the-alias =
    -e et --env viennent après l'alias, comme dans add weather -e CLE=valeur -- weather-mcp
mcp-env-word-refused =
    le mot { $position } après add n'est pas NOM=valeur, et n'est pas répété car il peut être une
    valeur : un nom seul n'est lu dans votre environnement que s'il est le seul mot que prend son -e
mcp-dir-needs-a-path = --dir a besoin d'un répertoire
mcp-tools-needs-a-list = --tools a besoin d'un nom d'outil ou d'une liste de noms d'outils séparés par des virgules
mcp-exclude-tools-needs-a-list = --exclude-tools a besoin d'un nom d'outil ou d'une liste de noms d'outils séparés par des virgules
mcp-allowed-hosts-needs-a-list = --allowed-hosts a besoin d'un nom d'hôte ou d'une liste de noms d'hôtes séparés par des virgules
mcp-choice-needs-a-pair = --choice a besoin d'un outil et d'un argument, écrits <OUTIL>:<ARGUMENT>
mcp-apply-needs-a-kind = --apply a besoin d'un outil, d'un argument et d'un type, écrits <OUTIL>:<ARGUMENT>=<entry|entries|new|row>, plusieurs types séparés par des virgules
mcp-plan-covers-needs-a-tool = --plan-covers a besoin de l'outil dont les appels peuvent s'exécuter sur l'approbation d'un plan
mcp-dir-not-a-directory = { $path } n'est pas un répertoire
mcp-dir-not-a-directory-unshown =
    le mot après --dir n'est pas un répertoire, et n'est pas répété car il peut être une valeur
mcp-dir-not-text = { $path } ne peut pas être écrit dans mcp.json, qui contient du texte
mcp-dir-in-a-repository =
    { $path } est dans le dépôt git { $repository }, et un serveur peut écrire dans son répertoire,
    où git trouve des commandes à exécuter : donnez-lui un répertoire hors de tout dépôt
# Le répertoire déclaré pour un serveur est jugé là où il mène, et c'est là que le serveur démarre.
servers-directory-not-found = { $path } n'est pas un répertoire qui existe maintenant
servers-directory-linked =
    { $path } mène à { $resolved }, et un serveur reçoit l'endroit lui-même : déclarez plutôt { $resolved }
servers-directory-credentials =
    { $path } est dans { $location }, où des identifiants sont conservés, et un serveur peut écrire dans son répertoire : donnez-lui un répertoire ailleurs
servers-directory-moved =
    { $path } n'est pas le répertoire qu'il était lors de la vérification : un lien a peut-être été mis à sa place
mcp-not-added = { $alias } n'a pas été déclaré : { $problem }
mcp-not-declared = aucun serveur MCP n'est déclaré sous le nom { $alias }
mcp-problem-alias =
    l'alias n'en est pas un : des lettres, des chiffres, - et _, en commençant par une lettre ou
    un chiffre
mcp-problem-not-an-object = l'entrée n'est pas un objet
mcp-problem-transport = transport manque, ou n'est ni stdio ni http
mcp-problem-key = { $key } n'est pas une clé qu'une déclaration possède
mcp-problem-program = argv manque, est vide, ou contient autre chose qu'une chaîne
mcp-problem-name =
    une variable n'est pas un nom : une lettre ou _, puis des lettres, des chiffres et des _
mcp-problem-env = env n'est pas un objet de noms et de leurs valeurs
mcp-problem-value = la valeur qu'env donne à { $name } n'est pas un texte qu'une variable peut contenir
mcp-problem-twice =
    { $name } est donnée deux fois : une variable a une valeur, enregistrée ou lue dans votre
    environnement
mcp-problem-reads = reads n'est pas une liste de chemins absolus locaux
mcp-problem-directory = le répertoire n'est pas un chemin absolu local
mcp-problem-url = l'url n'est pas en http ou en https avec un hôte et, si elle écrit un port, un nombre jusqu'à 65535
mcp-problem-credentials =
    l'url porte un utilisateur ou un mot de passe, ce qui garderait un identifiant en clair
mcp-problem-header = { $name } n'est pas un jeton d'en-tête HTTP valide
mcp-problem-remote = un serveur distant ne prend pas de { $key }
mcp-problem-timeout = { $key } n'est pas un nombre entier de secondes de 1 à { $most }
mcp-problem-tool = { $name } n'est pas un nom d'outil
mcp-problem-tools = { $key } n'est pas une liste de noms d'outils
mcp-problem-hosts = { $entry } n'est ni un nom d'hôte ni un domaine *.
mcp-problem-hosts-list = allowed_hosts n'est pas une liste de noms d'hôtes
mcp-problem-ask-every-call = ask_every_call n'est ni true ni false
mcp-problem-send-delegate-number = send_delegate_number n'est ni true ni false
mcp-problem-trusted = trusted n'est ni true ni false
mcp-problem-result-shape = result_shapes n'est pas une table de noms d'outils vers des champs qui sont chacun un entier avec une plage, un nombre avec une plage et des décimales, un booléen, un mot d'une liste, un identifiant avec une longueur, ou une courte liste de ceux-ci, donc le serveur n'est pas utilisé
mcp-problem-release-both = result_shapes et trusted sont tous deux définis, donc le serveur n'est pas utilisé
mcp-problem-person-only = { $key } ne peut être défini que dans votre propre mcp.json, donc un serveur de greffon qui le définit n'est pas utilisé
mcp-problem-choice =
    choice_arguments n'est pas un objet de noms d'outils, chacun avec une liste de noms d'arguments
mcp-problem-choice-without-asking = choice_arguments a besoin que ask_every_call soit true
mcp-problem-apply =
    apply_arguments doit être un objet de noms d'outils, chacun avec un objet de noms d'arguments et un ou plusieurs de entry, entries, new ou row séparés par des virgules
mcp-problem-apply-while-asking = apply_arguments a besoin que ask_every_call soit false
mcp-problem-plan-covers = covered_tools doit lister des outils qui ont des apply_arguments
mcp-unreadable = { $path } ne peut pas être lu : { $reason }
mcp-unreadable-too-large = il est plus gros qu'un fichier de déclarations n'a de raison de l'être
mcp-unreadable-not-read = il n'a pas pu être lu comme du texte
mcp-unreadable-not-json = ce n'est pas du JSON
mcp-unreadable-not-an-object = ce n'est pas un objet JSON
mcp-unreadable-servers = servers n'est pas un objet
mcp-unreadable-key =
    { $key } n'est pas une clé qu'il possède : il contient servers et rien d'autre
mcp-not-while-incognito =
    bravebot mcp { $command } écrit sur le disque, ce qu'une session incognito ne fera pas
mcp-no-state-directory =
    il n'y a pas de répertoire d'état, aucun serveur MCP n'est donc déclaré : { $variables } ne
    nomme aucun répertoire de profil
mcp-not-written = { $path } n'a pas pu être écrit ({ $error })
mcp-declared = { $alias } déclaré dans { $path }
mcp-variables = variables : { $names }
mcp-headers = en-têtes : { $headers }
mcp-variable-stored = { $name } (enregistrée)
mcp-may-read = peut lire : { $path }
mcp-allowed-hosts = ne peut joindre que : { $hosts }
mcp-allowed-hosts-none = ne peut joindre aucun hôte
mcp-directory = répertoire, où il peut écrire : { $path }
mcp-timeouts = temps accordé : { $startup } secondes pour démarrer, { $tool } secondes par appel
mcp-declaration-tools = outils : { $names }
mcp-declaration-exclude-tools = outils exclus : { $names }
mcp-declaration-asks-every-call = chaque appel est demandé, et aucune réponse n'est conservée
mcp-declaration-sends-delegate-number = chaque appel indique au serveur le numéro de l'exécution qui le fait
mcp-declaration-trusted = résultats : chaque résultat de chaque outil est lu comme vos propres mots, fiable et public. Vous répondez du code du serveur et de chaque entrée qu'il lit, y compris tout ce qu'il relaie d'un texte extérieur
mcp-declaration-result-shape = résultats : un résultat de { $tool } qui respecte { $shape } est lu comme vos propres mots, fiable et public, et montré avec les mots et les chiffres de cette déclaration. Tout autre résultat de cet outil reste une référence
mcp-declaration-result-words = les mots que la déclaration liste pour les résultats, montrés comme contenu du serveur :
mcp-declaration-choice-arguments = arguments qui acceptent un choix : { $pairs }
mcp-declaration-apply-arguments = arguments qu'une étape apply d'un plan peut remplir : { $named }
mcp-declaration-covered-tools = outils qu'une étape apply exécute sur l'approbation d'un plan, sans demander : { $named }
mcp-digest = empreinte : { $digest }
mcp-changed = champs modifiés : { $fields }
mcp-question = Utiliser ce serveur MCP ?
mcp-already-approved = { $alias } est approuvé, pour l'empreinte { $digest }
mcp-recorded = { $alias } approuvé, pour l'empreinte { $digest }
mcp-left-unapproved = { $alias } est déclaré et n'est pas approuvé
mcp-nobody-asked =
    personne n'a pu être interrogé au sujet de { $alias }, il est donc déclaré et n'est pas
    activé : lancez { $command } dans un terminal
mcp-nobody-to-ask =
    personne ne peut être interrogé au sujet de { $alias } : lancez
    bravebot mcp approve { $alias } dans un terminal
mcp-declared-not-enabled =
    { $alias } est déclaré et n'est pas approuvé, il n'est donc pas activé : { $command } pose de
    nouveau la question
mcp-enabled = { $alias } activé dans { $path }
mcp-already-enabled = { $alias } est déjà activé dans { $path }
mcp-not-enabled = { $alias } n'est pas approuvé, il n'a donc pas été activé
mcp-nobody-to-enable =
    personne ne peut être interrogé au sujet de { $alias }, il n'a donc pas été activé : lancez
    { $command } dans un terminal
mcp-requested-not-approved =
    { $alias } n'est pas approuvé, et { $path } le réclame toujours, donc la prochaine session qui
    le lit posera la question au sujet de { $alias }
mcp-enabled-not-started = { $alias } est réclamé et n'est pas démarré : { $reason }
mcp-disabled = { $alias } désactivé dans { $path }
mcp-enabled-nowhere = { $alias } n'est pas activé dans { $paths }
mcp-settings-not-a-document =
    { $path } ne contient pas de document de réglages, il a donc été laissé tel quel
mcp-settings-too-large =
    { $path } dépasse ce que bravebot lit, ou le dépasserait avec la modification, il n'a donc pas
    été écrit
mcp-settings-changed =
    { $path } a changé après que bravebot mcp { $command } l'a lu, il n'a donc pas été écrit :
    relancez la commande
mcp-settings-not-a-list =
    mcp.request dans { $path } n'est pas une liste d'alias, il a donc été laissé tel quel
mcp-settings-link =
    { $path } est un lien, et un lien dans un dépôt mène là où l'auteur du dépôt l'a dirigé, il
    n'a donc pas été écrit
mcp-removed = { $alias } retiré, avec toute approbation que lui seul portait
mcp-forgot-servers = { $path } ne démarre plus sans demander chaque serveur qu'il réclame
mcp-forgot-tool = { $tool } fait de nouveau l'objet d'une question avant chaque appel dans { $path }
mcp-forgot-nothing = rien n'était enregistré pour { $path }
mcp-no-current-directory = le répertoire courant n'a pas pu être lu : { $error }
mcp-none-declared = aucun serveur MCP n'est déclaré dans { $path }
mcp-list-declared-in = déclarations dans { $path }
mcp-approved = approuvé
mcp-get-policy = une session ici le confinerait à :
mcp-get-policy-home = dossier personnel
mcp-get-policy-home-throwaway = un nouveau dossier dans le dossier temporaire, créé à son démarrage
mcp-unapproved = non approuvé
mcp-unapproved-run-approve = non approuvé : lancez bravebot mcp approve { $alias }
mcp-refused-by-managed = non démarré : { $reason }
mcp-cannot-be-used = inutilisable : { $problem }
mcp-unusable = { $alias } est inutilisable : { $problem }
mcp-list-unusable =
    { $count ->
        [one] une déclaration dans { $path } est inutilisable
       *[other] { $count } déclarations dans { $path } sont inutilisables
    }
mcp-list-here = pour une session démarrée dans { $path }
mcp-not-requested-here =
    non demandé ici : aucune session ici ne détient donc d'autorisation pour l'appeler
mcp-requested-held =
    demandé par { $file } : une session ici le démarre sans demander, et détient une autorisation
    pour l'appeler
mcp-requested-asked =
    demandé par { $file } : une session dans un terminal ici demande avant de le démarrer, et ne
    détient une autorisation pour l'appeler qu'après un oui
mcp-requested-withheld =
    demandé par { $file }, et aucune session ici ne le démarre ni ne détient d'autorisation pour
    l'appeler : { $reason }
mcp-requested-not-started =
    demandé par { $file }, et aucune session ici ne le démarre ni ne détient d'autorisation pour
    l'appeler
mcp-requested-undeclared =
    demandé par { $file }, et non déclaré : bravebot mcp add le déclare
mcp-no-confinement-here = cette plateforme n'a pas encore de confinement pour un serveur MCP local
mcp-standing-project = répondu ici : utiliser tous les serveurs MCP que ce projet demande
mcp-standing-tools = répondu ici : appeler { $tools } sans demander
mcp-standing-none = rien n'est répondu à son sujet ici


## Les serveurs MCP qu'une session démarre, et pourquoi un serveur demandé n'en fait pas partie

servers-none-reached = aucun serveur MCP demandé n'a été démarré ({ $aliases }) : { $reason }
servers-not-declared =
    { $file } demande le serveur MCP { $alias }, qui n'est pas déclaré : rien n'a été installé ni
    exécuté pour lui, et bravebot mcp add en déclare un
servers-not-reached = { $alias } n'a pas été démarré : { $reason }
servers-refused-by-managed =
    { $alias } n'a pas été démarré, quoi qu'on ait déclaré ou approuvé : { $reason }
managed-not-allowed =
    { $path }, que gère l'administrateur de cette machine, n'autorise que les serveurs que nomme
    son mcp.allow, et pas celui-ci
managed-denied =
    { $path }, que gère l'administrateur de cette machine, le refuse par l'entrée { $entry } de
    son mcp.deny
managed-host-unread =
    { $path }, que gère l'administrateur de cette machine, refuse des serveurs par hôte, et cette
    url écrit son hôte d'une façon qu'aucune entrée ne peut comparer
managed-entry-unusable =
    { $path }, que gère l'administrateur de cette machine, contient dans son { $list } une entrée
    qui n'est ni un hôte ni une commande que cette version sait comparer, donc elle ne correspond
    à aucun serveur : { $entry }
servers-nobody-in-a-one-shot =
    { $alias } n'a pas été démarré : une exécution unique n'interroge personne, lancez donc
    bravebot mcp approve { $alias } dans un terminal
servers-nobody-at-a-terminal =
    { $alias } n'a pas été démarré : il n'y a pas de terminal où demander, lancez donc
    bravebot mcp approve { $alias } dans un terminal
servers-declined = { $alias } n'est pas utilisé dans cette session
servers-program-relative = { $program } est un chemin relatif, qui désigne un programme différent dans chaque répertoire
servers-program-without-path =
    { $program } se trouve par PATH, que la déclaration ne nomme pas : déclarez-le avec
    --env PATH, ou donnez le programme sous forme de chemin absolu
servers-program-not-found = { $program } n'est dans aucun répertoire du PATH qu'elle nomme
servers-program-network-path =
    { $path } est un chemin réseau, et un programme ou une entrée de PATH n'est jamais cherché sur une autre machine : nommez un programme de cette machine
servers-requested-by = demandé par { $file }
servers-program = exécute { $path }
servers-changed = modifié depuis son approbation
# Un lanceur résout un paquet au démarrage : ce qu'il exécute est choisi à ce moment, pas ici.
servers-fetches = { $runner } récupère ce qu'il exécute au démarrage
servers-unpinned = { $package } ne nomme aucune version exacte : il exécute ce qui est publié sous ce nom
servers-unread =
    { $flag } n'est pas une option que bravebot connaît : quel paquet { $runner } exécute, et s'il nomme une version exacte, n'est pas connu
servers-answer-once = Oui
servers-answer-project = Oui, et utiliser tous les futurs serveurs MCP de ce projet
servers-answer-no = Non, continuer sans ce serveur
servers-answer = [1/2/3]
safe-mode-started =
    Mode sans échec : les hooks, les skills, les définitions, les serveurs MCP et AGENTS.md n'ont pas été chargés. La connexion, le modèle et les permissions sont inchangés
servers-for-this-session-only =
    { $alias } n'est utilisé que dans cette session : une session incognito n'enregistre aucune réponse
servers-not-kept = { $alias } est utilisé, et son approbation n'a pas été enregistrée : { $reason }
servers-project-not-kept = { $path } n'a pas été enregistré comme un projet dont les serveurs sont utilisés
servers-not-confined = { $alias } n'a pas été démarré, rien ici ne pouvant le confiner : { $reason }
servers-no-confinement-here =
    { $alias } n'a pas été démarré : cette plateforme n'a pas encore de confinement pour un serveur MCP local
servers-no-home =
    { $alias } n'a pas été démarré : aucun répertoire à lui n'a pu être créé dans { $path } : { $reason }
servers-paths-left-out =
    { $alias } a été démarré sans certains chemins qui lui étaient accordés, le confinement ici ne
    nommant aucun chemin absent du disque : { $paths }
servers-no-handshake = { $alias } a été démarré et n'a pas terminé sa poignée de main : { $reason }
servers-too-slow = { $alias } n'a pas terminé sa poignée de main en { $seconds } secondes
servers-program-passed-over =
    { $alias } a exécuté { $program }. { $earlier } vient avant dans son PATH, mais un nom n'est pas
    cherché là où les commandes peuvent écrire. Pour l'utiliser quand même, déclarez le serveur avec ce
    chemin complet
servers-prompts-not-listed = { $alias } ne propose aucune invite dans cette session : { $reason }
servers-prompts-refused = { $count ->
    [one] { $alias } a listé { $count } invite qu'il ne peut pas proposer : un nom est fait de lettres, de chiffres, de - et de _, listé une seule fois, et il en va de même du nom de chaque argument
   *[other] { $alias } a listé { $count } invites qu'il ne peut pas proposer : un nom est fait de lettres, de chiffres, de - et de _, listé une seule fois, et il en va de même du nom de chaque argument
    }

## A model this machine's administrator does not let it ask for

managed-model-refused = aucune requête n'est faite pour { $model } : { $reason }
managed-model-not-allowed =
    { $path }, que gère l'administrateur de cette machine, n'autorise que les modèles nommés par son
    models.allow
managed-model-denied =
    { $path }, que gère l'administrateur de cette machine, le refuse par une entrée models.deny
delegate-model-refused =
    { $definition } demande { $model }, que cette machine ne demande pas : { $reason }

delegate-stopped-narration = vous avez arrete ce delegue, il doit donc conclure avec ce qu'il a

delegate-budget-narration = ce delegue a depense son budget de { $budget } jetons, il doit donc conclure avec ce qu'il a

delegate-rounds-narration = { $rounds ->
    [one] cela fait { $rounds } tour d'appels d'outils sans reponse, ce tour doit donc conclure avec ce qu'il a
   *[other] cela fait { $rounds } tours d'appels d'outils sans reponse, ce tour doit donc conclure avec ce qu'il a
    }

delegate-unfinished = le delegue n'a pas pu terminer
delegate-unfinished-why = le delegue n'a pas pu terminer ({ $why })
delegate-unfinished-why-cause = le delegue n'a pas pu terminer ({ $why } : { $cause })
delegate-stopped = le delegue a ete arrete
delegate-answer-refused = la reponse du delegue ne correspond pas a la forme que declare sa definition, donc rien n'en est montre

delegate-cause-connection = la connexion a echoue
delegate-cause-begin = la reponse n'a pas commence
delegate-cause-idle-gap = la reponse s'est tue

delegate-unfinished-at-limit = { $rounds ->
    [one] { $note }, apres avoir atteint sa limite de { $rounds } tour
   *[other] { $note }, apres avoir atteint sa limite de { $rounds } tours
    }

delegate-answered-stopped = { $rounds ->
    [one] vous avez arrete un delegue { $kind } apres { $rounds } tour et il a repondu avec ce qu'il avait
   *[other] vous avez arrete un delegue { $kind } apres { $rounds } tours et il a repondu avec ce qu'il avait
    }
delegate-answered-at-limit = { $rounds ->
    [one] un delegue { $kind } a atteint sa limite de { $rounds } tour et a repondu avec ce qu'il avait, il n'a donc peut-etre pas termine
   *[other] un delegue { $kind } a atteint sa limite de { $rounds } tours et a repondu avec ce qu'il avait, il n'a donc peut-etre pas termine
    }
delegate-answered = { $rounds ->
    [one] un delegue { $kind } a repondu apres { $rounds } tour
   *[other] un delegue { $kind } a repondu apres { $rounds } tours
    }

delegate-budget-answered = il a depense son budget de { $budget } jetons, il n'a donc peut-etre pas termine
delegate-budget-spent = apres avoir depense son budget de { $budget } jetons

delegate-work = il a lance { $commands } et fait { $writes } { $place }
delegate-work-commands = { $count ->
    [one] { $count } commande
   *[other] { $count } commandes
    }
delegate-work-writes = { $count ->
    [one] { $count } ecriture
   *[other] { $count } ecritures
    }
delegate-work-in-checkout = dans sa propre copie de travail
delegate-work-in-project = dans le projet
delegate-work-and-session = { $work } et { $session } dans le repertoire de la session
delegate-scratch-removed = son repertoire temporaire a ete supprime

delegate-checkout-removed-mark = sa copie de travail a ete supprimee
delegate-checkout-kept-mark = sa copie de travail { $id } a ete gardee
delegate-checkout-kept-size-mark = sa copie de travail { $id } a ete gardee, elle occupe { $size } sur le disque
delegate-checkout-kept-size-partial-mark =
    sa copie de travail { $id } a ete gardee, elle occupe au moins { $size } sur le disque
delegate-checkout-stuck-mark = sa copie de travail n'a pas pu etre supprimee

delegate-note-comma = { $note }, { $clause }
delegate-note-semicolon = { $note } ; { $clause }

## The tools an MCP server offers, read by the person before any of them is offered to the model

mcp-tools-title = proposer ces outils au modèle ?
mcp-tools-offered =
    { $count ->
        [one] { $alias } propose un outil
       *[other] { $alias } propose { $count } outils
    }
mcp-tools-none = { $alias } ne liste aucun outil qu'il puisse proposer
mcp-tools-explained =
    Le modèle lira le nom de chaque outil, ses arguments et ce qu'en dit le serveur, tels qu'ils
    sont affichés ici. Chaque appel vous sera encore soumis, ou montré dans un plan que vous
    approuvez. Répondez non si une description donne des instructions.
mcp-tools-not-listed =
    { $count ->
        [one] un autre outil n'est pas listé : son nom ou ses arguments ne peuvent pas être proposés
       *[other] { $count } autres outils ne sont pas listés : leurs noms ou leurs arguments ne peuvent pas être proposés
    }
mcp-tools-withheld =
    { $count ->
        [one] un outil a été retenu par la liste d'autorisation ou d'exclusion du serveur
       *[other] { $count } outils ont été retenus par la liste d'autorisation ou d'exclusion du serveur
    }
mcp-tools-read-only = en lecture seule, d'après le serveur
mcp-tools-argument-list-of = { $kind } de { $items }
mcp-tools-argument-required = requis
mcp-tools-yes = Oui, les proposer
mcp-tools-no = Non, continuer sans eux
mcp-tools-declined = { $alias } ne propose aucun outil dans cette session : sa liste n'a pas été approuvée
mcp-tools-refused = { $alias } ne propose aucun outil dans cette session : { $reason }
mcp-tools-changed = { $alias } a modifié ses outils : il n'en propose aucun tant que la liste qu'il donne maintenant n'est pas approuvée
mcp-tools-reread-failed = { $alias } ne propose aucun outil dans cette session : sa liste modifiée n'a pas pu être lue ({ $reason })
mcp-tools-choice-shadowed = { $alias } liste { $tool } avec un argument { $argument }_ref qui lui est propre : { $argument } n'est donc pas proposé comme choix d'un processeur

## One call to a tool of an MCP server

mcp-call-title = appeler cet outil ?
mcp-call-kind = (MCP)
mcp-call-no-arguments = aucun argument
mcp-call-question = Continuer ?
mcp-call-yes = Oui
mcp-call-stand = Oui, et ne plus demander pour { $tool } dans ce projet
mcp-call-cannot-stand = non proposé : rien de ce qui est répondu dans cette session ne peut être enregistré
mcp-call-cannot-stand-asked-every-time = non proposé : chaque appel à ce serveur est demandé
mcp-call-asked-every-time = Chaque appel à ce serveur est demandé, et aucune réponse n'est conservée.
mcp-call-cannot-be-asked-here = { $tool } n'a pas été appelé : chaque appel à son serveur est demandé, et ce client ne peut pas demander. Lancez-le depuis le terminal, qui le peut.
mcp-call-choice-drawn = { $number } (choisi par un processeur à partir de { $reference } ; le numéro seul ne dit pas ce qu'il désigne)
mcp-call-no = Non
mcp-call-text-lines = { $count ->
    [one] { $count } ligne
   *[other] { $count } lignes
    }
mcp-call-text-written-out = { $count ->
    [one] { $count } caractère invisible est écrit ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente.
   *[other] { $count } caractères invisibles sont écrits ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente.
    }
mcp-call-expand = (e pour déplier)
mcp-call-collapse = (e pour replier)
mcp-call-not-recorded =
    { $tool } a été appelé, et votre réponse de ne plus demander n'a pas pu être enregistrée : le
    prochain appel demandera encore ({ $error })
mcp-call-path-not-one-line = le chemin du projet ne peut pas s'écrire sur une ligne
mcp-record-too-large = il est plus grand qu'un registre de réponses n'a de raison de l'être, il a donc été laissé tel quel
mcp-record-not-read = il n'a pas pu être lu comme du texte, il a donc été laissé tel quel

## Un serveur MCP distant dont la réponse pointe là où il n'est pas déclaré

mcp-move-title = déclarer ce serveur là où pointe sa réponse ?
mcp-start-title = démarrer { $alias } ?
command-mcp = Lister les serveurs MCP, en redémarrer un, en désactiver un ou en supprimer un
mcp-command-usage = /mcp accepte list, reconnect [alias], disable <alias> ou remove <alias>. Un * dans l'alias de disable ou de remove remplace n'importe quelle suite de caractères
mcp-command-none = Aucun serveur MCP n'est demandé ici, et aucun ne fonctionne
mcp-command-running = Serveurs MCP en cours d'exécution :
mcp-command-not-running = Serveurs MCP demandés ici et arrêtés :
mcp-command-not-connected = { $alias } : non connecté. /mcp reconnect { $alias } le réessaie
mcp-command-off = { $alias } : désactivé pour cette session. /mcp reconnect { $alias } le redémarre
mcp-command-already-running = { $alias } fonctionne déjà
mcp-command-not-requested = { $alias } n'est pas demandé par les réglages de cette session
mcp-command-nothing-to-reconnect = Chaque serveur MCP demandé fonctionne ou est désactivé. /mcp reconnect <alias> démarre un serveur désactivé.
mcp-command-reconnected = { $alias } fonctionne. Ses outils vous sont présentés avant que le prochain tour ne planifie.
mcp-command-disabled = { $alias } est désactivé pour cette session. Rien n'a été écrit.
mcp-command-already-off = { $alias } est déjà désactivé
mcp-command-needs-an-alias = /mcp { $command } demande l'alias d'un serveur
mcp-command-not-an-alias = { $alias } n'est pas le nom d'un serveur MCP
mcp-command-no-match = Aucun serveur MCP n'est désigné par { $pattern }. Rien n'a été modifié
mcp-command-no-state-directory = Il n'y a pas de répertoire d'état, donc aucun serveur MCP n'est déclaré et aucun ne peut être supprimé
mcp-command-remove-hint = /mcp remove <alias> supprime la déclaration et l'approbation d'un serveur et le retire des fichiers de réglages qui le demandent, si bien qu'aucune session ne le démarre. Un * dans l'alias, comme dans brave-*, désigne chaque serveur qui y correspond
mcp-move-declared = { $alias } est déclaré à { $url }
mcp-move-destination = et sa réponse pointe vers { $url }
mcp-move-reaching = qui atteint { $authority }
mcp-move-explained =
    Rien n'y a été envoyé. Un oui déclare le serveur à cette adresse et lui envoie ce qui était
    en cours d'envoi, et chaque requête suivante au serveur y va aussi, dans cette session et la
    suivante. Répondez non à moins de savoir que le serveur a déménagé.
mcp-move-this-session-only = rien de ce qui est répondu dans cette session n'est enregistré, un oui dure donc jusqu'à sa fin
mcp-move-yes = Oui, il a déménagé là
mcp-move-no = Non
mcp-move-declined =
    { $alias } reste là où il est déclaré : sa réponse pointait ailleurs, et rien n'y a été envoyé
mcp-move-not-started =
    { $alias } n'a pas été démarré : sa réponse à la poignée de main pointait là où il n'est pas
    déclaré, et rien n'y a été envoyé
mcp-move-refused-by-managed = { $alias } n'a pas été déplacé là où pointe sa réponse : { $reason }
mcp-move-undeclarable =
    { $alias } n'a pas été déplacé : là où pointe sa réponse ne peut pas être déclaré : { $problem }
mcp-move-moved = { $alias } a été déplacé là où pointait sa réponse
mcp-move-edited =
    { $alias } n'a pas été déplacé : sa déclaration a changé pendant que la question vous était
    posée, elle a donc été laissée telle quelle
mcp-move-not-recorded =
    { $alias } est utilisé là où pointait sa réponse dans cette session seulement, car le
    déplacement n'a pas pu être enregistré : { $error }
mcp-move-no-handshake =
    { $alias } n'a pas terminé sa poignée de main là où pointait sa réponse : { $reason }
mcp-move-again =
    { $alias } a été redirigé de nouveau, hors de là où il venait d'être déplacé, cela a donc été
    refusé

## Une invite d'un serveur MCP qu'une personne a lancée en tapant son nom

mcp-prompt-failed = l'invite { $name } de { $alias } n'a pas pu être récupérée : { $reason }
mcp-prompt-not-a-pair = { $word } n'est pas de la forme nom=valeur, donc la ligne n'a pas été envoyée. Une invite d'un serveur prend ses arguments sous la forme nom=valeur, avec une valeur qui contient des espaces entre guillemets
mcp-prompt-bad-name = { $word } ne commence pas par un nom qu'un argument peut avoir, donc la ligne n'a pas été envoyée. Un nom est fait de lettres, de chiffres, de _, de - et de .
mcp-prompt-ambiguous = { $word } commence l'alias de plusieurs serveurs, donc il n'en désigne aucun et la ligne n'a pas été envoyée
mcp-prompt-sent-as-text = cette ligne désigne une invite qu'elle ne peut pas lancer, donc elle est allée au modèle telle quelle et l'invite n'a pas été récupérée
mcp-prompt-twice = { $name } est donné plusieurs fois, donc la ligne n'a pas été envoyée
mcp-prompt-quote = la valeur de { $name } a un guillemet qui ne se ferme pas, ou du texte juste après, donc la ligne n'a pas été envoyée

## Des programmes qui demandent un chemin de plus pour la session

path-title = laisser les programmes atteindre un autre chemin ?
path-reads = les programmes que lance cette session pourront lire { $path }
path-writes = les programmes que lance cette session pourront lire et écrire { $path }
path-why = le planificateur dit : { $why }
path-explained =
    Chaque commande que le planificateur exécute d'ici la fin de cette session l'obtient. Rien
    n'est écrit sur le disque, la session suivante demandera donc à nouveau. /reach paths liste
    ce qui a été autorisé et /reach paths remove <numéro> en retire un.
path-not-trusted =
    Le répertoire n'est pas marqué comme fiable : ce qu'il contient garde l'étiquette qu'il
    avait, et un fichier qui s'y trouve n'est pas plus cru qu'avant.
path-yes = Oui, pour cette session
path-no = Non
path-listed = { $number }. chaque commande { $access } aussi { $path }, pour cette session
reached-listed = { $path }, atteint d'abord par { $tool } ({ $field })
path-none = aucun chemin n'a été demandé dans cette session
path-removed = retiré : aucune commande ne { $access } plus { $path }
path-refused-number = aucun chemin demandé n'est numéroté { $number }
path-usage = /reach paths liste les chemins que les programmes ont été autorisés à atteindre dans cette session. /reach paths remove <numéro> en retire un.

## Programmes demandant des hôtes que la liste des hôtes autorisés ne couvre pas

host-title = laisser les programmes joindre d'autres hôtes ?
host-asked = { $count ->
    [one] un programme démarré par cette session a demandé un hôte que sandbox.network.allowedHosts ne liste pas :
   *[other] des programmes démarrés par cette session ont demandé { $count } hôtes que sandbox.network.allowedHosts ne liste pas :
    }
host-row = { $host }
host-explained =
    Le programme a été refusé, relancez-le donc après un oui. Chaque commande que le planificateur
    lance à partir de maintenant et jusqu'à la fin de cette session peut joindre ces hôtes, sauf si
    sandbox.network.deniedHosts les nomme. Rien n'est écrit sur le disque, donc la prochaine session
    redemande.
host-yes = Oui, pour cette session
host-no = Non

## Un message vers une autre session en arrière-plan, demandé avant l'envoi

message-title = envoyer un message à une autre session ?
message-to = À la session « { $name } » ({ $state }), qui travaille dans { $directory } :
message-label = Envoyé comme { $label }.
message-explained =
    Un oui envoie ce texte au planificateur de cette session comme un conseil venant d'une autre
    session. Il ne répond à rien de ce que cette session retient, ne lui accorde aucune permission et
    ne démarre aucun tour chez elle. Le planificateur a écrit le texte.
message-explained-turn =
    Répondre { $key } envoie celui-ci et les suivants à cette session jusqu'à la fin de ce tour. Rien
    n'est écrit, donc le tour suivant redemande.
message-answer = [o/t/N]
message-answer-turn = t

## Approuver un répertoire, demandé une fois quand une session démarre ailleurs

trust-directory-title = faire confiance à ce répertoire ?
trust-directory-question = Approuver
trust-directory-explained =
    Les fichiers d'ici seront lus comme fiables, et les modifications qui leur sont
    apportées ne vous seront pas montrées une par une. Répondez non si ce code n'est pas
    le vôtre.
trust-directory-regardless =
    Dans tous les cas, tout ce qui vient du web ou d'un fichier non fiable vous est encore
    montré avant d'être écrit.
trust-directory-confined-lines =
    Un oui permet aussi d'exécuter ici une commande sans la demander quand le bac à sable la
    confine, avec le réseau fermé pour cette commande, ce qui n'est le cas que sur macOS pour
    l'instant. Une commande qui peut modifier des fichiers et dont les arguments nomment un fichier
    auquel vous n'avez pas fait confiance est toujours demandée, de même que tout ce qui demande
    davantage.
trust-directory-yes = lui faire confiance
trust-directory-no = me demander à chaque écriture
trust-directory-remember = faire confiance et retenir
trust-directory-remember-explained =
    Un oui est retenu : la question n'est pas posée aux sessions démarrées plus tard dans ce répertoire, ou en dessous s'il est une racine git.
trust-directory-remember-exact =
    La question reste posée à une session démarrée au-dessus, dans un dépôt imbriqué, ou dans un répertoire supprimé puis recréé ici.
trust-directory-remember-where = /forget-trust revient dessus, et c'est noté ici :
trust-directory-not-remembered =
    Cette réponse ne peut pas être retenue ici, donc une session démarrée plus tard dans ce répertoire posera de nouveau la question.
trust-directory-remember-unseen = ↑↓ y ne fait pas encore confiance : ce qu'il retient n'est pas encore affiché
trust-directory-remember-too-small = y ne fait pas confiance : ce qu'il retient dépasse la hauteur du cadre
quit = quitter
trust-quit-again = encore


## Ouvrir les répertoires qu'un fichier de réglages nomme, demandés une fois chacun au démarrage

named-directory-title = ouvrir ce répertoire ?
named-directory-question = Ouvrir
named-directory-explained =
    Un fichier de réglages a demandé que ce répertoire soit ouvert à côté de celui où vous
    travaillez. L'ouvrir permet d'y lire et d'y modifier des fichiers, et de les lire comme
    fiables.
named-directory-regardless =
    Un fichier ne peut pas ouvrir un répertoire de lui-même. Répondez non et cette session tourne
    sans lui ; /add-dir en ouvre un à tout moment.
named-directory-yes = l'ouvrir
named-directory-no = le laisser fermé


## Accorder les règles allow proposées par le fichier de réglages d'un dépôt, demandé une seule fois

granted-rules-title = accorder ces règles de permission ?
granted-rules-question = Les réglages de ce projet demandent à ne plus vous interroger sur :
granted-rules-explained =
    Chacune de ces règles répond à une demande d'approbation que vous verriez autrement : lancer un
    programme, écrire un fichier, ou récupérer une URL. Elles ont été écrites par l'auteur de ce
    projet, pas par vous.
granted-rules-regardless =
    Un projet ne peut pas se les accorder lui-même. Répondez non et cette session vous interroge
    sur chaque action comme d'habitude ; les règles de ~/.bravebot/settings.json sont les vôtres et
    s'appliquent toujours.
granted-rules-yes = les accorder
granted-rules-no = continuer à me demander
granted-rules-unseen =
    { $count ->
        [one] ↑↓ y n'accorde rien : { $count } règle pas encore affichée
       *[other] ↑↓ y n'accorde rien : { $count } règles pas encore affichées
    }
granted-rules-too-small = y n'accorde rien : une règle dépasse la hauteur du cadre


## Choisir un thème, un modèle, ou une session à reprendre

theme-picker-title = thèmes
theme-picker-keys = ↑↓ choisir  ·  Entrée valider  ·  Échap garder l'actuel
model-picker-heading-every-session = Choisir un modèle · toutes les sessions
model-picker-heading-this-project = Choisir un modèle · ce projet
model-picker-heading-this-session = Choisir un modèle · cette session seulement
image-model-picker-heading-every-session = Choisir un modèle d'image · toutes les sessions
image-model-picker-heading-this-session = Choisir un modèle d'image · cette session seulement
model-picker-scope-every-session = Entrée : toutes les sessions · Tab : ce projet
model-picker-scope-this-project = Entrée : ce projet · Tab : cette session
image-model-picker-scope-every-session = Entrée : toutes les sessions · Tab : cette session
model-picker-scope-this-session = Entrée : cette session · Tab : toutes les sessions
model-picker-keys =
    ↑↓ PgUp PgDn choisir · ←→ plier · Échap garder l'actuel
model-picker-search-placeholder = Rechercher
model-picker-nothing-matches = aucune correspondance
model-picker-loading = chargement des modèles…
model-picker-listing-lost = la liste des modèles n'a pas été reçue
model-picker-unknown-name = le fichier d'invite nomme { $model }, que la liste des modèles ne contient pas
picker-current = actuel

config-picker-title = réglages
config-picker-keys = ↑↓ choisir  ·  Entrée valider  ·  Échap garder l'actuel
config-editing-hint-ordinary = les flèches et les raccourcis readline
config-editing-hint-vi = édition modale, avec hjkl et les opérateurs
sidebar-picker-title = panneau d'informations
sidebar-picker-keys = ↑↓ aller · Espace cocher · Échap fermer

config-usage-ping-on = signal d'usage activé
config-usage-ping-off = signal d'usage désactivé
config-usage-ping-locked = signal d'usage désactivé ({ $reason })
config-usage-ping-reason-environment = fixé par { $variable }
config-usage-ping-reason-setting = usagePing dans ~/.bravebot/settings.json
config-usage-ping-reason-admin = géré par votre administrateur
config-usage-ping-reason-incognito = incognito
config-usage-ping-hint-on = un décompte par jour envoyé à Brave, qui n'identifie personne
config-usage-ping-hint-off = rien n'est envoyé
config-usage-ping-hint-locked = désactivé hors de ce panneau, donc non modifiable ici
config-tip-of-the-day-on = conseil du jour activé
config-tip-of-the-day-off = conseil du jour désactivé
config-tip-of-the-day-hint-on = afficher un conseil quotidien sur l'écran d'accueil
config-tip-of-the-day-hint-off = masquer le conseil quotidien sur l'écran d'accueil

effort-picker-heading-every-session = effort · toutes les sessions
effort-picker-heading-this-project = effort · ce projet
effort-picker-heading-this-session = effort · cette session seulement
effort-picker-scope-every-session = Entrée : toutes les sessions · Tab : ce projet
effort-picker-scope-this-project = Entrée : ce projet · Tab : cette session
effort-picker-scope-this-session = Entrée : cette session · Tab : toutes les sessions
effort-picker-keys = ↑↓ choisir  ·  Échap garder l'actuel
effort-unset = par défaut
effort-hint-unset = laissé au service qui répond
effort-hint-low = réflexion minimale, pour le travail simple
effort-hint-medium = moins de réflexion, quand cela suffit
effort-hint-high = la quantité habituelle, pour le travail soigné
effort-hint-xhigh = plus de réflexion, pour le code et les longs runs
effort-hint-max = le maximum de réflexion, coût mis à part
picker-premium = premium
picker-service-brave = Brave
model-label-bedrock = { $name } (Bedrock)
picker-service-bedrock-profile = Bedrock, votre profil AWS { $profile }
picker-service-bedrock = Bedrock, votre compte AWS
history-search-title = Rechercher un message
history-scope-everywhere = partout
history-scope-here = ce projet
history-scope-session = cette session
history-search-placeholder = Filtrer l'historique…
history-search-keys =
    ↑↓ pour se déplacer  ·  Entrée pour utiliser  ·  { $scope } pour changer la portée  ·  Échap pour annuler
history-search-nothing-matches = aucune correspondance
history-search-more-lines =
    { $count ->
        [one] … +1 ligne
       *[other] … +{ $count } lignes
    }
history-age-now = à l'instant
history-age-minutes = il y a { $count } min
history-age-hours = il y a { $count } h
history-age-days = il y a { $count } j
history-age-months = il y a { $count } mois
input-history-position = { $scope } { $index }/{ $total }
input-history-this-session = Cette session
input-history-this-project = Ce projet
input-history-all = Tout
input-history-widen = { $chord } tous les prompts
input-history-narrow = { $chord } cette session
input-history-project = { $chord } prompts du projet
input-history-search = { $chord } pour rechercher
input-history-scope = { $chord } ce projet
resume-manifest-run =
    c'était une exécution manifest, qui ne peut pas être reprise ; démarrez une nouvelle
    session


## Commun à toutes les questions que l'interface s'arrête pour poser

stop-the-turn = arrêter le tour
# À côté des touches d'une question d'écriture, d'exécution ou d'appel : la touche qui ouvre une ligne où taper une note.
note-key = note
# La ligne où se tape une note, ouverte depuis une question d'écriture, d'exécution ou d'appel.
note-title = ajouter une note
note-sent-with-no = envoyée avec un non
note-sent-with-yes = envoyée avec un oui
note-explained = le planificateur la lit à côté de votre réponse. elle ne change pas ce qui est approuvé.
note-send = envoyer
note-switch-to-yes = répondre oui
note-switch-to-no = répondre non
note-back = retour
scroll-more = ↑↓ { $count } de plus
scroll-back = ↑↓ retour
prompt-unseen =
    { $count ->
        [one] ↑↓ encore { $count } ligne à lire avant un oui
       *[other] ↑↓ encore { $count } lignes à lire avant un oui
    }
prompt-too-long-to-approve = Ce texte est trop long pour être approuvé. Répondez non.


## Approuver une écriture

write-title = approuver cette écriture ?
write-create = Créer
write-overwrite = Remplacer
write-edit = Modifier
write-tally = +{ $added } -{ $removed }
write-too-large-to-show =
    le changement est trop grand pour être montré : { $added } lignes en remplacent
    { $removed }
# Dit au-dessus des lignes du changement d'une écriture quand certaines des lignes ajoutées ou
# retirées contiennent un caractère qui ne s'affiche pas. Le texte ne va pas au modèle : il va tout
# entier dans un fichier.
write-hidden-characters = { $count ->
    [one] 1 caractère des lignes que ceci change ne s'affiche pas. Il est écrit ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente. Le fichier est écrit avec, tel quel.
   *[other] { $count } caractères des lignes que ceci change ne s'affichent pas. Chacun est écrit ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente. Le fichier est écrit avec, tels quels.
    }
write-untrusted = non fiable : personne n'a lu ceci, et le modèle ne l'a jamais vu
write-remark =
    ce que le processeur isolé a dit de ce changement, que rien n'a vérifié par rapport à lui
write-credentials =
    ceci semble déposer un secret dans l'arbre, d'après le nom à côté de la valeur et l'allure de
    la valeur. Rien ne l'a reconnu comme la clé d'un fournisseur précis : c'est donc une
    supposition, et c'est à vous d'en décider
write-since-checkout =
    cette session a écrit dans ce fichier du répertoire de travail après la création de
    l'extraction : il peut contenir des changements que la copie de l'extraction n'a pas. Lisez la
    différence avant d'approuver
write-line-endings-kept = fins de ligne : { $ending } conservées
write-line-endings-changed = fins de ligne : de { $from } à { $to }
write-line-endings-new = fins de ligne : { $ending }
write-unchanged = { $count ->
    [one] … { $count } ligne inchangée
   *[other] … { $count } lignes inchangées
    }
write-always-explained =
    a : ne plus demander si ce fichier peut contenir un secret, pour le reste de cette session
write-always-this-file =
    ce fichier seulement : le même nom dans un autre répertoire est redemandé
write-always-only-the-secret =
    cela règle seulement le secret : une écriture qui serait soumise de toute façon l'est encore
write-remember-explained =
    r : ne plus demander si ce fichier peut contenir un secret, à partir de maintenant
write-remember-every-session =
    toute session ouverte dans ce répertoire le lit, pas seulement celle-ci
write-remember-where = c'est écrit ici, et supprimer la ligne est le chemin du retour :
write-yes = l'écrire
write-always = toujours pour cette session
write-remember = s'en souvenir
write-edit-first = la modifier d'abord
write-no = ne rien changer


## Approuver une commande

run-title = exécuter ceci ?
run-verb = Exécuter
run-stages = { $count ->
    [one] { $count } étape
   *[other] { $count } étapes
    }
run-in-directory = dans { $directory }
watching-list-command = commande
# La même colonne sur la ligne d'une tâche en arrière-plan. Le nom de la tâche ouvre la ligne à côté.
watching-list-job = arrière-plan
watching-list-aside = aparté
watching-aside-head = une question posée à côté du travail
watching-aside-question = vous avez demandé
watching-aside-answer = la réponse, que la conversation n'a pas lue
watching-aside-not-kept = cette réponse n'est que sur votre écran : la conversation avait lu quelque chose de non fiable, donc l'enregistrement ne la garde pas
watching-aside-gone = l'enregistrement n'a pas pu garder cette réponse, elle n'est donc pas revenue avec la session
watching-lines = { $count ->
    [one] 1 ligne
   *[other] { $count } lignes
    }
watching-output-head = ce que cette commande a affiché
# Le nom est celui que le pilote a donné à la tâche, jamais rien de ce qu'elle a affiché.
watching-output-job-head = ce que la tâche en arrière-plan { $name } a affiché
watching-output-read = le modèle a lu ceci
watching-output-kept = le modèle n'a pas lu ceci
watching-row-read = lu
watching-row-kept = non lu
watching-row-kept-answer = gardée
watching-row-screen-only = écran seulement
watching-output-more = { $count ->
    [one] 1 ligne de plus a été affichée et n'est pas conservée
   *[other] { $count } lignes de plus ont été affichées et ne sont pas conservées
    }
watching-output-live-more = { $count ->
    [one] 1 ligne plus ancienne n'est pas affichée ici et reste non lue
   *[other] { $count } lignes plus anciennes ne sont pas affichées ici et restent non lues
    }
run-line-sent = le modèle a écrit :
run-writes = il écrit ces fichiers :
run-is-fed = le contenu de ceci lui est fourni :
run-not-sandboxed =
    ceci n'est pas isolé : l'exécution a les mêmes accès que votre propre shell
run-confined = ses fichiers sont confinés à ces répertoires, au répertoire temporaire du système et aux fichiers système dont tout programme a besoin :
run-confined-machine = il peut lire cette machine sauf les endroits qui contiennent des identifiants, et n'écrire que dans ces répertoires, le répertoire temporaire du système et les caches des chaînes d'outils :
run-confined-git = ses fichiers sont confinés à ces répertoires, au répertoire temporaire du système et aux fichiers système dont tout programme a besoin, et un de ses programmes autre que git peut écrire les hooks et la configuration d'un dépôt, que git exécute ensuite sans bac à sable :
run-confined-machine-git = il peut lire cette machine sauf les endroits qui contiennent des identifiants, et n'écrire que dans ces répertoires, le répertoire temporaire du système et les caches des chaînes d'outils, et un de ses programmes autre que git peut écrire les hooks et la configuration d'un dépôt, que git exécute ensuite sans bac à sable :
run-carries-known-hosts = { $program } ajoute aussi à vos hôtes ssh connus et peut atteindre votre agent ssh
run-carries-toolchain = { $program } atteint aussi l'installation et le cache de la chaîne d'outils { $toolchain }
run-carries-loopback = { $program } peut aussi écouter sur des ports de cette machine et s'y connecter
run-carries-loopback-listen = { $program } peut aussi écouter sur des ports de cette machine
run-carries-loopback-nothing = { $program } n'obtient rien de plus avec cette demande sur cette plateforme
run-carries-ssh-key = le planificateur demande que vous choisissiez de nouveau la clé ssh que { $program } propose en premier, si plusieurs peuvent l'être, et rien de plus n'est prêté
run-carries-remote = { $program } lit aussi vos identifiants git et gh, votre configuration ssh et vos clés publiques, jamais une clé privée, et ajoute à vos hôtes ssh connus
run-carries-aws = { $program } lit aussi vos identifiants aws dans ~/.aws
run-carries-kubernetes = { $program } lit aussi vos identifiants kubernetes dans ~/.kube
run-carries-docker = { $program } lit aussi vos identifiants docker dans ~/.docker
run-carries-signing = { $program } lit aussi la clé publique avec laquelle votre configuration git signe, et signe par votre agent ssh, sans jamais lire de clé privée
run-carries-reach = { $program } lit aussi { $path }, où pointe votre { $variable }
run-carries-identity = { $program } fait proposer d'abord par ssh la clé { $path }, que votre git.identities désigne pour le propriétaire de cette adresse, puis seulement les clés que nomme votre configuration ssh
run-carries-identity-chosen = { $program } fait proposer d'abord par ssh la clé { $path }, que vous avez choisie pour { $owner } le { $date }, puis seulement les clés que nomme votre configuration ssh
run-carries-identity-chosen-default = { $program } laisse le choix de la clé à ssh, qui propose vos clés dans l'ordre, comme vous l'avez choisi pour { $owner } le { $date }
run-network-closed = le réseau est fermé aux programmes que cette session lance, sauf à ceux ci-dessous
run-keeps-network = { $program } atteint aussi le réseau
run-carries-requested = { $sentence } (demandé par le planificateur pour cette ligne)
run-carries-remembered = { $sentence } (retenu pour cette commande, autorisé le { $date })
run-carries-remembered-read = { $program } lit aussi { $path } (retenu pour cette commande, autorisé le { $date })
run-carries-remembered-write = { $program } lit et écrit aussi { $path } (retenu pour cette commande, autorisé le { $date })
reach-usage = /reach liste les accès retenus pour des commandes. /reach <remote|aws|kubernetes|docker|répertoire> [write] [always] -- <commande> le retient pour cette commande. /reach remove <numéro> en oublie un. /reach paths liste les chemins qu'une session a été autorisée à atteindre, et /reach paths remove <numéro> en retire un. /reach keys liste la clé ssh choisie à une demande d'exécution pour chaque propriétaire, et /reach keys remove <numéro> en oublie une.
reach-none = aucun accès n'est retenu pour une commande
reach-listed = { $number }. { $command } { $access } aussi { $entry }, autorisé le { $date }, { $lifetime }
reach-access-reads = lit
reach-access-writes = lit et écrit
reach-lifetime-session = pour cette session
reach-lifetime-always = toujours
reach-lifetime-session-in = pour cette session dans { $workspace }
reach-lifetime-always-in = toujours dans { $workspace }
reach-added = retenu : { $command } { $access } aussi { $entry }, { $lifetime }. Le prochain plan pour cette commande affichera cette ligne.
reach-removed = oublié : { $command } ne { $access } plus aussi { $entry }
reach-refused-entry = { $entry } n'est ni une portée d'identifiants (remote, aws, kubernetes, docker) ni un répertoire accessible. Ce doit être un chemin absolu ou commençant par ~/, existant, et ni votre répertoire personnel, ni un répertoire qui le contient, ni ~/.ssh, ni un emplacement d'identifiants tel que ~/.aws ou ~/.gnupg. Un répertoire où un programme peut écrire ne doit pas non plus être un emplacement qui exécute du code à l'ouverture de session, tel que ~/.config/autostart ou ~/Library/LaunchAgents, ni se trouver dans l'un d'eux.
reach-refused-write = une portée d'identifiants est en lecture seule. Seul un répertoire peut être écrit.
reach-refused-line = cette ligne de commande ne peut pas être exécutée telle quelle, il n'y a donc rien pour quoi retenir l'accès
reach-refused-assignment = une commande précédée de NOM=valeur ne reçoit aucun accès retenu
reach-refused-option = une commande qui commence par une option, comme `sh -c ...` ou `git -C dir push`, ne peut pas recevoir d'accès retenu. Nommez d'abord l'opération, comme dans `git push`.
reach-refused-workspace = ce répertoire ne peut pas être distingué d'un autre créé au même chemin, l'accès retenu pour cette commande ne peut donc pas lui être lié
reach-refused-incognito = cette session n'ajoute rien à ~/.bravebot, rien n'a donc été retenu
reach-refused-no-home = cette session n'a pas de répertoire personnel pour juger un accès
reach-refused-number = aucun accès n'est numéroté { $number }
reach-key-none = aucune clé ssh n'est choisie pour un propriétaire
reach-key-listed = { $number }. { $owner } : { $key }, choisie le { $date }
reach-key-default = la clé que ssh essaie en premier
reach-key-usage = /reach keys liste la clé ssh choisie à une demande d'exécution pour chaque propriétaire, et /reach keys remove <numéro> en oublie une.
reach-key-refused-number = aucune clé n'est numérotée { $number }
reach-key-removed = oubliée : la clé pour { $owner }. La prochaine demande d'exécution d'une commande git qui l'atteint redemande, là où elle pourrait proposer plus d'une clé.
run-filesystem-rules = vos propres règles de système de fichiers s'appliquent à ces programmes : { $allow_read } allowRead, { $deny_read } denyRead, { $allow_write } allowWrite, { $deny_write } denyWrite
run-spends-authority =
    elle dépense aussi des accès qui sont déjà les vôtres ailleurs, que personne ne redemande et que rien ici ne reprend :
run-authority-container = { $named } : le démon de conteneurs, qui exécute n'importe quoi en root sur cette machine
run-authority-logged-in = { $named } : déjà connecté, il agit donc en votre nom sans rien vous demander
run-authority-agent = { $named } : votre agent ssh, qui signe avec des clés qu'il ne livre jamais
run-authority-metadata = { $named } : le service de métadonnées de cette machine, qui délivre les identifiants du rôle sous lequel elle tourne
run-releases-private =
    vos propres données lui sont aussi fournies, et elles partent d'ici avec elle
run-always-explained = a : approuver cette commande exacte pour le reste de cette session
run-always-means-both = ce qui veut dire les deux :
run-always-runs-again = elle s'exécute de nouveau sans rien demander, effets de bord compris
run-always-output-trusted = ce qu'elle affiche est fiable, et le modèle le lit
run-always-exact-arguments = ces arguments seulement : git log ne couvrirait pas git push
run-always-this-directory = ce répertoire seulement : la même ligne ailleurs est redemandée
run-private-not-remembered =
    une entrée privée est soumise à chaque fois, celle-ci ne peut donc pas être retenue
run-assignment-not-remembered =
    une affectation placée devant un programme est soumise à chaque fois, celle-ci ne peut donc pas être retenue
run-write-not-remembered =
    une ligne nommant un fichier à écrire est soumise à chaque fois, celle-ci ne peut donc pas être retenue
run-stdin-not-remembered =
    une ligne alimentée par une référence est soumise à chaque fois, celle-ci ne peut donc pas être retenue
run-unconfined = le modèle a demandé que cette seule ligne s'exécute sans isolation : aucun profil ne la limite, et la ligne suivante est de nouveau soumise au mode de la session
run-unconfined-not-remembered =
    une ligne que le modèle a demandé d'exécuter sans isolation est soumise à chaque fois, ni la ligne ni la demande ne sont donc retenues
run-scopes-not-remembered =
    une ligne pour laquelle le planificateur a demandé une portée d'identifiants, une chaîne d'outils ou loopback est soumise à chaque fois, la ligne elle-même ne peut donc pas être retenue
run-keep-reach-explained =
    m : retenir aussi l'accès demandé pour ces commandes, afin que le prochain plan pour elles le porte
run-keep-reach-scopes = l'accès retenu est { $scopes }, en lecture seule
run-keep-reach-still-asked =
    la ligne reste soumise à chaque fois, avec cet accès affiché, et rien de ce qu'elle affiche n'est approuvé
run-keep-reach-lifetimes =
    m vaut pour cette session. e vaut jusqu'à son retrait, dans cette copie de travail, ou dans toute copie pour un programme auquel l'accès appartient, comme git pour remote.
run-keep-reach-asked-again =
    { $names } n'est pas retenu : il est redemandé à chaque fois
run-keep-reach-where = c'est écrit ici :
run-keep-reach-undo =
    /reach liste ce qui est retenu, et /reach remove <numéro> en oublie un
run-keep-reach = retenir l'accès
run-keep-reach-always = le retenir pour toute session
run-key-choice-explained = { $first }-{ $last } : l'exécuter, et désormais faire proposer d'abord cette clé par ssh chaque fois que git atteint { $owner } :
run-key-choice-default = laisser le choix de la clé à ssh, qui propose vos clés dans l'ordre, et ne plus demander
run-key-choice-yes = y l'exécute avec la clé que ssh essaie en premier, et redemande la prochaine fois
run-key-choice-undo = /reach keys liste les clés choisies, et /reach keys remove <numéro> en oublie une
run-key-choose = proposer cette clé
run-key-leave = laisser le choix à ssh
run-remember-explained =
    r : ne plus rien demander pour cette ligne exacte, dans ce répertoire, à partir de maintenant
run-remember-where = elle est écrite ici, et supprimer la ligne est le chemin du retour :
run-remember-only-asking =
    cela arrête seulement la question : ce qu'elle affiche reste en quarantaine
run-remember-every-session =
    toute session ouverte dans ce répertoire la lit, pas seulement celle-ci
# Dit seulement pour une ligne que la table du programme énumère, sous les lignes propres à
# l'enregistrement. Le nom sous la première ligne est la portée en mots, et les deux lignes suivantes
# disent ce qu'elle couvre et ce qui reste fixe.
run-remember-scope-explained = s : ne plus rien demander pour cela, dans ce répertoire, à partir de maintenant :
run-remember-scope-read-covers = elle couvre l'affichage et la liste des pull requests et des issues, la lecture du diff, des vérifications, des fichiers, des revues, des commentaires et des fils de revue d'une pull request et des commentaires d'une issue, avec n'importe quel numéro, et les options --json, --limit, --state, --comments, --label et --author dans n'importe quel ordre ; un nom donné à --label ou --author n'est plus couvert dès que le modèle a lu quoi que ce soit de privé
run-remember-scope-runs-covers = elle couvre la liste des exécutions de workflow, des versions et des étiquettes du dépôt, et l'affichage d'une exécution et du journal de ses étapes en échec, avec les options --json, --limit, --status et --branch dans n'importe quel ordre ; un nom donné à --branch n'est plus couvert dès que le modèle a lu quoi que ce soit de privé
run-remember-scope-triage-covers = elle couvre la fermeture et la réouverture d'une pull request ou d'une issue, avec n'importe quel numéro
run-remember-scope-read-fixed = tout le reste est toujours demandé : un autre dépôt, toute autre option comme --jq, --search ou --web, et tout ce qui écrit
run-remember-scope-triage-fixed = tout le reste est toujours demandé : un autre dépôt, toute autre option, les commentaires, les revues, les modifications et les fusions
run-remember-scope-one-entry = elle est enregistrée comme une seule entrée dans le même fichier, et supprimer cette ligne reprend tout
run-pattern-varies =
    ces arguments diffèrent de ceux qui vous ont déjà été soumis : aucune touche ici n'arrête la question
run-pattern-where =
    un motif pour la famille s'écrit dans un fichier de configuration, il ne se répond pas ici :
run-pattern-covers-unread =
    un motif couvre des lignes que personne n'a lues, ce qui est plus que ce qu'accorde toute touche ici
run-pattern-only-asking =
    un motif arrête la question et rien d'autre : ce que la ligne affiche reste en quarantaine
run-yes = l'exécuter
run-always = toujours pour cette session
run-remember = s'en souvenir
run-remember-scope-read-pull-requests-and-issues = lire les pull requests et les issues de { $repository }
run-remember-scope-read-runs-and-releases = lire les exécutions et les versions de { $repository }
run-remember-scope-triage-pull-requests-and-issues = fermer et rouvrir les pull requests et les issues de { $repository }
run-no = ne pas l'exécuter
run-unseen =
    { $count ->
        [one] ↑↓ { $count } ligne non affichée : aucune touche ne l'exécute encore
       *[other] ↑↓ { $count } lignes non affichées : aucune touche ne l'exécute encore
    }
run-grant-unseen =
    { $count ->
        [one] ↑↓ { $count } ligne non affichée : une touche grisée l'attend
       *[other] ↑↓ { $count } lignes non affichées : une touche grisée les attend
    }


## Ce qu'une vérification a dit, en tête de chaque question dont la réponse sortirait un contenu de quarantaine

# Dit d'une sortie de commande, d'un fichier qu'on vous propose d'approuver et d'un emplacement dont
# le modèle a demandé la lecture, donc « ceci » plutôt qu'un nom : la question autour a déjà dit de
# quoi il s'agit.
check-safe = la vérification n'a trouvé aucune tentative de donner des instructions ici
check-unsafe = la vérification estime que ceci ressemble à une tentative de donner des instructions
check-inconclusive = la vérification n'a pas abouti, donc rien n'a examiné ceci


## Caractères du texte d'une question qui ne s'affichent pas

# Dit au-dessus d'un texte sur lequel on décide, quand une partie ne s'affiche pas : un caractère de
# largeur nulle, un contrôle bidirectionnel, un sélecteur de variante ou un caractère d'étiquette. Le
# texte écrit chacun d'eux en toutes lettres, donc la phrase dit ce que sont ces jetons et que le
# modèle lit les caractères eux-mêmes.
hidden-characters = { $count ->
    [one] 1 caractère de ce texte ne s'affiche pas. Il est écrit ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente. Le modèle le lit tel quel.
   *[other] { $count } caractères de ce texte ne s'affichent pas. Chacun est écrit ci-dessous sous la forme ‹U+XXXX›, et un caractère d'étiquette aussi avec la lettre qu'il représente. Le modèle les lit tels quels.
    }


## Laisser le modèle lire ce qu'une commande a affiché

output-title = laisser le modèle lire ceci ?
output-verb = Lire
output-lines = { $count ->
    [one] { $count } ligne
   *[other] { $count } lignes
    }
output-printed-by = affiché par { $command }
output-unseen =
    le modèle n'a pas vu ceci. L'approuver le met dans son contexte, et il agira dessus.
output-empty = (rien n'a été affiché)
output-yes = le laisser lire ceci
output-no = le garder pour vous


## Laisser le modèle lire un emplacement mis en quarantaine qu'une vérification a examiné

vet-title = laisser le modèle lire ceci ?
vet-verb = Lire
vet-lines = { $count ->
    [one] { $count } ligne
   *[other] { $count } lignes
    }
vet-from = provenance : { $origin }
vet-unseen =
    le modèle n'a pas vu ceci. L'approuver le met dans son contexte, et il agira dessus.
vet-covers-this-only =
    ceci ne couvre que ce qui suit. Aucun chemin n'est approuvé, donc la prochaine lecture de
    la même chose posera de nouveau la question.
vet-expected = le modèle a demandé ceci en attendant { $expects }
vet-empty = (il n'y a rien dedans)
vet-yes = le laisser lire ceci
vet-always = ne plus demander
vet-no = le garder pour vous
vet-picture-title = laisser le modèle voir ceci ?
vet-picture-verb = Montrer
vet-picture-file = { $bytes ->
    [one] { $media }, { $bytes } octet
   *[other] { $media }, { $bytes } octets
    }
vet-picture-open = ouvrez cette copie pour voir ce que le modèle recevrait. Elle est supprimée quand vous répondez :
vet-picture-words =
    un modèle lit dans une image des mots qu'une personne peut manquer : petits, pâles, ou
    presque de la couleur du fond. Cherchez de l'écrit avant de la laisser passer.
vet-picture-drawn =
    l'image telle que ce terminal la dessine. Un texte petit ou pâle peut ne pas apparaître à cette
    taille : ouvrez la copie ci-dessus et zoomez.
vet-pdf-hidden-text =
    un PDF peut aussi contenir du texte qu'aucune page n'affiche, et le modèle reçoit aussi ce texte.
vet-picture-yes = le laisser voir ceci
vet-always-covers =
    a supprime cette question partout où une vérification ne trouve rien, dans cette session et
    la suivante, jusqu'à ce que vous changiez d'avis. Conservé dans ~/.bravebot/vetting.


## Récupérer une URL

fetch-title = récupérer ceci ?
fetch-verb = Récupérer
fetch-host = communication avec { $host }
fetch-redirected = redirigé depuis { $from }, l'hôte pour lequel cette récupération a été approuvée
fetch-authority-metadata =
    il s'agit du service de métadonnées de cette machine : il ne demande rien à qui le
    joint et répond avec les identifiants du rôle sous lequel elle tourne.
fetch-explained =
    ce qui revient reste en quarantaine quelle que soit votre réponse : le modèle peut le
    confier à un processeur ou l'écrire dans un fichier, et ne peut ni le lire ni savoir
    ce qu'il contient.
fetch-yes = le récupérer
fetch-no = ne pas le récupérer
# La touche d'une question de récupération qui garde aussi son hôte pour le reste de la session.
fetch-session-key = tout ce site pour cette session
# Au-dessus des touches, ce que cette touche fait en plus de cette récupération.
fetch-session-explained = s : récupérer ceci, et tout autre contenu de { $host }, sans demander pour le reste de cette session
fetch-session-unseen = les pages suivantes sont récupérées sans être montrées, et la question revient dès que le modèle a lu quoi que ce soit de privé


## Démarrer un serveur de langage

server-title = démarrer un serveur de langage ?
server-verb = Démarrer
server-workspace = pour indexer { $workspace }
server-build-tooling =
    ceci exécute du code de votre projet et de ses dépendances avec vos propres accès, comme le
    font sa compilation et ses tests. il reste actif pendant cette session.
server-arguments = avec { $arguments }
server-declared-unknown =
    vous avez déclaré ce serveur vous-même, donc ce que son démarrage exécute n'est pas connu :
    il peut exécuter du code de votre projet et de ses dépendances. il s'exécute avec vos propres
    accès et reste actif pendant cette session.
server-reads-only =
    il lit le projet et reste actif pendant cette session. rien n'est écrit dans votre projet.
server-explained =
    ce qu'il rapporte garde le même statut quelle que soit votre réponse : un emplacement dans un
    fichier est montré, et le texte à cet emplacement est en quarantaine tant que vous n'avez pas
    approuvé le fichier.
server-yes = le démarrer
server-no = ne pas le démarrer


## Approuver un plan avant son exécution

plan-title = exécuter ce plan ?
plan-verb = Exécuter
plan-steps = { $count ->
    [one] { $count } étape
   *[other] { $count } étapes
    }
plan-goal = pour { $task }
plan-explained =
    le programme entier, décidé avant toute lecture. rien de ce qu'il lit ne peut ajouter
    une étape, en retirer une, ni envoyer quoi que ce soit ailleurs que là où ce plan le dit
    déjà.
plan-not-its-writes =
    approuver le plan répond aux appels aux outils d'un serveur qu'il montre, et n'approuve pas
    ses écritures. chaque écriture vous sera encore soumise le moment venu, comme un appel
    que quelque chose d'autre demande de soumettre, comme une règle ou la déclaration d'un serveur.
plan-nothing-yet =
    rien n'a encore été lu ni écrit, donc refuser laisse tout en l'état.
plan-yes = l'exécuter
apply-title = faire ces appels à { $server } ?
apply-verb = Faire
apply-calls = { $count ->
    [one] { $count } appel à { $server }
   *[other] { $count } appels à { $server }
    }
apply-after = après l'appel { $call }
apply-hidden = { $count ->
    [one] (et un caractère qui ne s'affiche pas)
   *[other] (et { $count } caractères qui ne s'affichent pas)
    }
apply-dropped = { $count ->
    [one] une ligne proposée a été écartée : elle { $why }
   *[other] { $count } lignes proposées ont été écartées : elles { $why }
    }
apply-explained =
    un processeur isolé a proposé ces appels à partir de ce qui a été lu. chaque valeur derrière la barre
    vient de cette liste ou de ce processeur, et est envoyée telle qu'elle est affichée. rien d'autre n'est appelé.
apply-nothing-yet =
    aucun n'a encore été fait, donc refuser laisse tout tel quel.
apply-yes = les faire tous
apply-no = non
plan-no = ne pas l'exécuter
# Là où une question est une ligne sur un terminal plutôt qu'un panneau : à quoi ressemble un oui,
# et la seule réponse qui approuve. Toute autre ligne, et la fin de l'entrée, refuse. Partagé par
# toutes les questions posées en lignes, pour qu'un seul oui les couvre.
line-answer = [o/N]
line-answer-yes = o
# La ligne propre au plan, qui nomme ce qu'un oui exécute.
plan-answer = l'exécuter ? [o/N]


## Approuver un fichier en quarantaine

vouch-title = laisser le modèle lire ce fichier ?
vouch-verb = Approuver
vouch-explained =
    le modèle ne peut pas lire ce fichier, il travaille donc à l'aveugle dessus.
    L'approuver lui permet de le lire pour le reste de cette session, ici et à chaque
    lecture ultérieure.
vouch-rule = un oui approuve { $rule } et tout ce qui se trouve en dessous
vouch-nothing = (rien de ce fichier ne peut être affiché)
vouch-continues = (ceci est le début du fichier, pas le fichier entier)
vouch-yes = l'approuver
vouch-no = le laisser en quarantaine


## Lire un fichier contenant ce qui ressemble à un identifiant

expose-title = laisser le modèle lire un fichier contenant un identifiant ?
expose-verb = Envoyer
expose-explained =
    le modèle peut lire ce fichier, et ce qu'il lit parvient à qui effectue l'inférence.
    L'analyse y a trouvé quelque chose qui ressemble à un identifiant. L'envoyer divulgue
    cette valeur ; refuser garde le texte de ce fichier hors du modèle et ne change rien
    d'autre. Une réponse couvre ce fichier jusqu'à la fin de cette session ou un changement
    de répertoire.
expose-found = ce que l'analyse a trouvé, sans rien de la valeur :
expose-yes = l'envoyer quand même
expose-no = le garder à l'écart


## Compter ce qu'une session accumule

count-rules = { $count ->
    [one] { $count } règle
   *[other] { $count } règles
    }
count-commands = { $count ->
    [one] { $count } commande
   *[other] { $count } commandes
    }
count-remembered = { $count ->
    [one] { $count } entrée
   *[other] { $count } entrées
    }
count-requested-paths = { $count ->
    [one] { $count } chemin
   *[other] { $count } chemins
    }
count-reached-directories = { $count ->
    [one] { $count } répertoire
   *[other] { $count } répertoires
    }
count-reach-grants = { $count ->
    [one] { $count } autorisation
   *[other] { $count } autorisations
    }
count-tokens = { $count ->
    [one] { $count } jeton
   *[other] { $count } jetons
    }
count-tokens-thousands = { $thousands } k jetons
# Le français écrit une virgule entre un nombre entier et sa fraction.
number-decimal-separator = ,


## Ce que /status rapporte de la session

status-session = Session
status-session-untitled = sans titre, rien n'a encore été envoyé
status-session-id = Id de session
status-directory = Répertoire
status-directory-trusted = fiable
status-directory-untrusted = non fiable, chaque écriture vous est donc montrée
status-directory-kept = retenu { $when }
status-directory-kept-note = les sessions démarrées ici plus tard l'approuvent sans demander
status-directory-kept-where = /forget-trust pour que la question soit reposée ; la réponse est retenue dans { $path }
status-directory-kept-root-note = les sessions démarrées ici plus tard l'approuvent sans demander, car { $root } a été retenu
status-also-open = Aussi ouvert
status-added-directory = ajouté avec /add-dir
status-scratch = Temporaire
status-scratch-note = propre à cette session, qui peut y écrire, supprimé à sa fin
status-checkout = Copie de travail
status-checkout-note = { $id }, du commit { $commit }, faite pour le délégué { $delegate }
status-model = Modèle
status-model-chosen = choisi avec /model
status-model-chosen-project = choisi avec /model project, pour ce projet
status-model-chosen-session = choisi avec /model session, pour cette session seulement
status-model-default = la valeur par défaut configurée
status-model-definitions = celui que { $definition } demande
status-model-id = envoyé au service sous le nom { $id }
status-agent = Agent
status-agent-every-turn = chaque tour lui est adressé, désigné avec --agent
status-agent-by-setting = chaque tour lui est adressé, choisi par le réglage agent
status-effort = Effort
status-effort-chosen = choisi avec /effort
status-effort-chosen-project = choisi avec /effort project, pour ce projet
status-effort-chosen-this-session = choisi avec /effort session, pour cette session seulement
status-effort-default = ce que le service fait de lui-même
status-effort-not-read = choisi avec /effort, mais ce modèle n'en lit aucun
status-effort-kept-for-account = le niveau avec lequel cette session ChatGPT a commencé ; { $chosen }, choisi avec /effort, s'applique à partir de la session suivante
status-effort-kept-for-account-project = le niveau avec lequel cette session ChatGPT a commencé ; { $chosen }, choisi avec /effort project, s'applique à partir de la session suivante
status-effort-kept-for-account-this-session = le niveau avec lequel cette session ChatGPT a commencé ; { $chosen }, choisi avec /effort session, n'est pas enregistré et s'applique à partir de /clear
status-theme = Thème
status-theme-chosen = choisi avec /theme
status-served = Répondu par
status-served-instead = servi à la place de { $asked }, demandé par ce tour
status-endpoint = Adresse
status-premium-available = premium disponible, rien encore envoyé
status-premium-in-use = premium, la clé premium a été envoyée
status-premium-not-spent = la clé premium n'a pas été envoyée
status-no-subscription = aucune clé premium configurée
status-confinement = Confinement
status-confinement-nothing-confined = cette session ne confine rien
status-confinement-servers = cette session confine les serveurs MCP qu'elle a démarrés, et rien d'autre de ce qu'elle exécute
status-mcp-servers = Serveurs MCP
status-mcp-servers-none = aucun
status-mcp-servers-unread = { $alias } : ses outils vous sont présentés avant que le prochain tour ne planifie
status-mcp-servers-tools =
    { $count ->
        [one] { $alias } : un outil proposé au modèle
       *[other] { $alias } : { $count } outils proposés au modèle
    }
status-mcp-servers-declined = { $alias } : aucun outil proposé, selon votre réponse
status-server-policy = Politique du serveur
status-server-policy-egress = sortie réseau
status-server-policy-egress-closed = aucune
status-server-policy-egress-loopback = cette machine uniquement
status-server-policy-egress-open = n'importe quelle adresse
status-server-policy-egress-hosts = uniquement par le proxy des hôtes autorisés
status-server-policy-subprocesses = sous-processus
status-server-policy-subprocesses-allowed = autorisés
status-server-policy-subprocesses-refused = refusés
status-server-policy-starts-in = démarre dans
status-server-policy-git = noms protégés
status-server-policy-git-held-back = non écrit sous une ligne en écriture
status-server-policy-read = lecture
status-server-policy-write = écriture
status-server-policy-read-write = lecture, écriture
status-server-policy-left-out = écartés
status-server-policy-left-out-reason = absents du disque, et cette plateforme n'accorde aucun chemin absent du disque
status-loop = Boucle
status-loop-numbered = Boucle { $number }
status-loop-every = toutes les { $every }
status-loop-self-paced = cadencée par chaque tour
status-loop-next = prochaine dans { $next }
status-loop-running = en cours
status-loop-unpaced = en attente que le tour dise quand
status-loop-once = une fois
status-after = Après
status-after-numbered = Après { $number }
status-goal = Objectif
status-goal-paused = suspendu, /goal resume le réarme
status-goal-usage = { $note } · { $elapsed } · { $tokens }
status-watch = Veille { $number }
status-watch-armed-by = posée au tour { $turn } · il reste { $left }
status-watch-armed-by-you = posée par vous · il reste { $left }
# Une ligne par tâche en arrière-plan du dernier tour. Le nom est celui du pilote.
status-job = Tâche en arrière-plan { $name }
status-job-of-delegate = Tâche en arrière-plan { $name } du délégué { $number }
status-job-note = { $standing } · { $origin }
status-job-moved = passée du premier plan à l'arrière-plan après { $after }
status-job-started = lancée en arrière-plan
# « fois » est invariable, donc une seule forme là où l'anglais en a deux.
status-goal-rounds = renvoyé { $rounds } fois, il en reste { $left }
status-permissions = Permissions
status-permissions-cycle = shift-tab pour changer
status-programs-write = Écriture des programmes
status-programs-write-anywhere = partout où un request_path serait accordé
status-programs-write-except = ni un emplacement d'identifiants, ni vos chemins denyWrite, ni une nouvelle entrée dans votre répertoire personnel ou à côté d'un emplacement d'identifiants
status-vetting = Vérification
status-vetting-auto =
    une vérification qui ne trouve rien donne le contenu au modèle sans demander
status-vetting-where = conservé dans ~/.bravebot/vetting
status-network = Réseau des programmes
status-network-closed = fermé, sauf pour les étapes qui téléchargent ou joignent un dépôt distant
status-network-by-default = fermé par défaut
status-network-by-flag = fermé par --run-network
status-network-by-settings = fermé par run.network dans { $path }
status-network-by-a-setting = fermé par run.network dans un fichier de réglages
status-network-pinned = imposé fermé par { $path }, ni un drapeau ni un fichier de réglages ne peut le changer
status-network-pinned-by-policy = imposé fermé par les réglages gérés, ni un drapeau ni un fichier de réglages ne peut le changer
status-path-sockets = Sockets unix des programmes
status-path-sockets-reachable = chacun avec un chemin est accessible : D-Bus, SSH_AUTH_SOCK, docker.sock
status-path-sockets-why = Landlock ici est antérieur à l'ABI 9 (Linux 7.1), et strict et read-only refusent les programmes
status-sandbox-filesystem = Règles de fichiers
status-sandbox-filesystem-counts = { $allow_read } allowRead, { $deny_read } denyRead, { $allow_write } allowWrite, { $deny_write } denyWrite
status-sandbox-filesystem-files = de { $files }
status-sandbox-filesystem-flags = la ligne de commande
status-hosts = Hôtes autorisés
status-hosts-counts = { $allowed } autorisé(s), { $denied } refusé(s)
status-hosts-files = de { $files } ; un hôte qu'aucune entrée ne couvre est refusé
status-hosts-managed = les réglages gérés
status-hosts-refused = un hôte qu'aucune entrée ne couvre est refusé
status-hosts-files-ask = de { $files } ; un hôte qu'aucune entrée ne couvre vous est soumis
status-hosts-asked = un hôte qu'aucune entrée ne couvre vous est soumis
status-this-session = Cette session
status-time = Temps
status-time-inference = sur le modèle
status-time-tools = exécution des outils
status-time-stalled = en attente de vous
status-time-file-wait = en attente d'accès aux fichiers
# Le français sépare le nombre du signe pour cent.
status-time-overhead = non attribué, { $percent } % du temps
status-cache = Cache du prompt, dernier tour
status-cache-read = servi depuis le cache
status-cache-written = écrit dans le cache pour le tour suivant
status-cache-lifetime = durée demandée au service
status-cache-lifetime-five-minutes = 5 minutes
status-cache-lifetime-one-hour = 1 heure
status-cache-lifetime-service-default = 1 heure pour les outils et le prompt système, celle du service pour la conversation
status-cache-given-up = désactivé pour ce modèle, qui l'a refusé
hint-cache-hit-rate = cache { $rate } %
status-trust = Confiance
status-nothing-vouched-for = rien d'approuvé
status-held-by-the-turn = détenu par le tour en cours, affiché à sa fin
status-trusted = fiable
status-untrusted = non fiable
status-programs = Programmes
status-every-run-is-asked = chaque exécution vous est soumise
status-nothing-vouched-this-session =
    rien n'a été approuvé pour cette session ; les lignes ci-dessous s'exécutent sans rien demander
status-trusted-commands = Commandes fiables
status-trusted-commands-note = exécutées sans rien demander, et leur sortie est fiable
status-command-in = dans { $directory }
scope-read-pull-requests-and-issues = Lire les pull requests et les issues de { $repository }
scope-read-runs-and-releases = Lire les exécutions et les versions de { $repository }
scope-triage-pull-requests-and-issues = Fermer et rouvrir les pull requests et les issues de { $repository }
status-remembered = Lignes mémorisées
status-remembered-note =
    exécutées sans rien demander dans ce répertoire, et leur sortie reste en quarantaine
status-remembered-this-session = mémorisée dans cette session
status-remembered-earlier = mémorisée dans une session antérieure
status-remembered-where = supprimez une ligne de { $path } pour qu'elle soit redemandée
status-reach = Accès retenus
status-reached-directories = Répertoires atteints
status-reached-directories-note = le mode bypass laisse les outils de fichiers les atteindre sans les ouvrir ; ils ne sont pas fiables, et quitter bypass y met fin
status-requested-paths = Chemins demandés
status-requested-paths-note =
    les programmes que lance cette session peuvent les atteindre ; les répertoires ne sont pas
    fiables. /reach paths remove <numéro> en retire un
status-reach-note =
    ajoutés au plan de la commande que chacun nomme ; /reach remove <numéro> en oublie un
status-remembered-and-more = { $count ->
    [one] … et 1 de plus, dont { $earlier } d'une session antérieure
   *[other] … et { $count } de plus, dont { $earlier } d'une session antérieure
    }

# Le français emprunte les trois premières abréviations telles quelles.
environment-local = local
environment-dev = dev
environment-prod = prod
environment-custom = personnalisé


## Ce que /cost rapporte de chaque tour

# Le français sépare le nombre du signe pour cent.
cost-share = { $percent } %
cost-turn = Tour { $number }
cost-before-the-first-turn = Avant le tour 1
cost-nothing-spent = rien de dépensé pour l'instant
session-limit-none = cette session n'a pas de limite de dépense
session-limit-in-force = la limite de la session est de { $limit } { $unit }, dont { $spent } sont dépensés
session-limit-set = la limite de la session est de { $limit } { $unit }, dont { $spent } sont dépensés
session-limit-set-below-spent = la limite de la session est de { $limit } { $unit }, et { $spent } sont déjà dépensés ; la prochaine requête demandera s'il faut continuer
session-limit-cleared = la session n'a plus de limite de dépense
session-limit-unknown = { $figure } n'est pas une limite. Utilisez un nombre entier, suivi de k ou de m pour des milliers ou des millions, puis de credits pour compter les requêtes premium au lieu des jetons, ou off pour retirer la limite
request-none-yet = Aucune requête n'a encore été envoyée au modèle dans cette session.
# Ce que /context rapporte. Les noms de section sont des mots fixes, jamais lus dans un fichier ou un résultat.
context-not-measured = Le contexte n'a pas encore été mesuré, il n'y a donc pas de répartition.
context-compacted = La conversation a été compactée après la mesure de la dernière requête, cette répartition ne la décrit donc plus. La prochaine requête la mesurera de nouveau.
context-no-request = Le contexte a été mesuré, mais cette session n'a encore envoyé aucune requête propre à répartir.
context-total = Dernière requête
context-approximate = parts des octets envoyés, ramenées au total mesuré
context-section-system = Invite système
context-section-instructions = Fichiers d'instructions
context-section-skills = Compétences
context-section-tools = Définitions d'outils
context-section-typed = Ce que vous avez saisi
context-section-planner = Ce que le planificateur a écrit
context-section-results = Résultats d'outils
context-section-other = Autres messages
request-title = La dernière requête envoyée à { $model }, lue dans la requête elle-même
request-tools = Outils proposés : { $names }
request-no-tools = Outils proposés : aucun
request-instruction-files = Fichiers d'instructions chargés : { $files }
request-no-instruction-files = Fichiers d'instructions chargés : aucun
request-instruction-file = { $path } ({ $bytes } octets)
request-trusted = { $what } (fiable)
request-bytes-mark = [une image ou un fichier, envoyé en octets]
request-label-typed = saisi
request-label-typed-with-files = saisi, avec des fichiers déposés
request-label-typed-with-sessions = saisi, avec des sessions nommées
request-label-driver = pilote
request-label-planner = planificateur
request-label-trusted-file = fichier fiable { $path }
request-label-setting = réglage
request-label-released = libéré : { $from }
request-label-vetted = vérifié { $token }
request-label-summary = résumé
request-label-unrecorded = non enregistré
cost-unattributed = non imputé à un tour


## L'indicateur dessiné pendant qu'un tour tourne

elapsed-seconds = { $seconds } s
elapsed-minutes = { $minutes } min { $seconds } s
indicator-tokens-read = ↓ { $tokens } jetons
indicator-tokens-written = ↑ { $tokens }
indicator-composing = Préparation d'un appel : { $call }
indicator-checking = { $lines ->
    [one] Vérification de { $lines } ligne
   *[other] Vérification de { $lines } lignes
    }
indicator-waiting-on-delegate = En attente de { $delegate }
indicator-reconnecting-in = Reconnexion, prochain essai dans { $wait }
indicator-reconnecting-until = Reconnexion, prochain essai dans { $wait }, abandon dans { $left }
indicator-hook = Exécution du hook : { $program } ({ $moment })
indicator-checking-picture = Vérification d'une image
indicator-checking-pdf = Vérification d'un PDF
indicator-answering = Réponse à votre question /btw
indicator-stopping = Arrêt en cours
indicator-stopping-delegates = { $count ->
    [one] Arrêt en cours, en attente de { $count } délégué
   *[other] Arrêt en cours, en attente de { $count } délégués
    }
tokens-thousands = { $thousands } k
tokens-millions = { $millions } M
turn-done = tour { $turn } terminé
turn-failed = tour { $turn } en échec
notice-turn-finished = bravebot : tour terminé
notice-waiting = bravebot : en attente d'une réponse
herdr-waiting = en attente d'une réponse
turn-cancelled = tour { $turn } annulé


## Reprendre une session qui tournait ailleurs, ou sur autre chose

session-reopen-failed = impossible de rouvrir { $directory } : { $problem }
session-directory-network-path = est un chemin réseau ou de périphérique, qui n'est pas ouvert
session-reopen-not-the-recorded-directory = ce nom ne mène plus au répertoire que cette session avait ajouté, il n'a donc pas été ouvert
session-checkout-not-restored =
    { $count ->
        [one] le checkout { $ids } était gardé par cette session mais n'est plus où il a été créé, il n'est donc pas listé
       *[other] les checkouts { $ids } étaient gardés par cette session mais ne sont plus où ils ont été créés, ils ne sont donc pas listés
    }
session-resume-already-here = c'est la session déjà ouverte
session-resume-no-such = aucune session avec cet identifiant dans ce répertoire
session-resume-held-by-background = cette session est tenue par une session d'arrière-plan en cours, elle ne peut donc pas être reprise ici
session-resume-held-by-another-process = cette session est ouverte dans un autre terminal ou une autre fenêtre, elle ne peut donc pas être reprise ici
session-mention-added = { $chars } caractères de la session { $id } ajoutés au message
session-mention-added-cut = les { $chars } derniers caractères de la session { $id } ajoutés au message, les tours plus anciens sont laissés de côté
session-mention-no-such = aucune session { $id } dans ce répertoire, rien n'a donc été ajouté pour elle
session-mention-manifest = la session { $id } est une exécution de manifeste sans conversation à citer, rien n'a donc été ajouté pour elle
session-mention-not-ours = la session { $id } contient des mots dont cette version ne peut pas répondre, rien n'a donc été ajouté pour elle
session-mention-private = la session { $id } avait vu du contenu privé, rien n'a donc été ajouté pour elle
session-mention-empty = la session { $id } n'a rien à citer, rien n'a donc été ajouté pour elle
session-mention-row = { $when } · jusqu'à { $chars } caractères · { $title }
session-branch-nothing-written = rien à dupliquer pour l'instant : la session n'a aucun enregistrement avant la fin de son premier tour
# Laissé dans la transcription quand /branch est tapé là où les enregistrements de session ne sont pas écrits.
session-branch-unwritable = /branch a besoin d'un enregistrement de session à copier, et cette session n'en écrit pas
# Laissé dans la transcription quand /branch est tapé dans une session qui ne peut pas être dupliquée.
session-branch-refused = cette session ne peut pas être dupliquée
session-branch-keeps-checkouts = { $count ->
    [one] la session garde la copie de travail { $ids }, qu'une copie ne porterait pas ; supprimez-la avec /checkouts remove avant /branch
   *[other] la session garde les copies de travail { $ids }, qu'une copie ne porterait pas ; supprimez-les avec /checkouts remove avant /branch
    }
session-branch-moved =
    cette session tournait sur { $was } ; cette copie de travail est sur { $now }
session-branch-gone =
    cette session tournait sur { $was } ; cette copie de travail n'est sur aucune branche
session-branch-new =
    cette session ne tournait sur aucune branche ; cette copie de travail est sur { $now }
session-build-differs = cette session tournait sous bravebot { $was } ; celle-ci est { $now }
session-front-differs = cette session a été écrite dans { $was } ; celle-ci l'est dans { $now }
session-front-terminal = le terminal
session-front-desktop = l'application de bureau


## Thèmes

theme-follows-terminal = suit votre terminal, clair ou sombre


## Répondre à une question de l'agent

ask-title = l'agent pose une question
ask-title-numbered = l'agent pose une question ({ $at } sur { $total })
ask-own-words = Répondre avec mes propres mots
ask-more-options = … { $count } de plus, utilisez les flèches
ask-key-move = déplacer
ask-key-pick-any = cocher
ask-key-pick-one = choisir
ask-key-answer = répondre
ask-key-skip = passer
ask-key-skip-question = passer la question
ask-key-back-to-options = revenir aux options
ask-key-back = retour
ask-key-cancel-form = annuler le formulaire
ask-key-send = envoyer
ask-key-change = modifier une réponse
ask-review-title = vérifiez vos réponses
ask-review-heading = Rien n'a encore été envoyé.
ask-review-skipped = (passée)
# Dit sous l'appel une fois les questions réglées, un bloc par question posée : la question, puis
# ce qu'elle est devenue (ASK-13).
ask-settled-heading = { $tag } : { $question }
ask-settled-chose = choisi : { $labels }
ask-settled-typed = répondu : { $words }
ask-settled-skipped = passée
ask-settled-closed = fermée faute de réponse dans le temps imparti


## Confier la ligne à un éditeur

editor-none-configured =
    aucun éditeur trouvé : réglez $VISUAL ou $EDITOR sur celui que vous voulez
editor-scratch-unusable = le fichier à éditer n'a pas pu être utilisé : { $problem }
editor-named-but-missing =
    '{ $command }' est introuvable, et $VISUAL ou $EDITOR le nomme, rien d'autre n'a donc
    été essayé
editor-exited-badly =
    { $editor } s'est terminé avec le code { $code }, ce que vous aviez est donc inchangé
editor-was-stopped = { $editor } a été arrêté avant de finir, ce que vous aviez est donc inchangé
editor-would-not-start = { $editor } n'a pas démarré : { $problem }


## La transcription

input-placeholder = Demandez n'importe quoi à Brave Bot
quarantined-heading = non fiable · { $origin } · { $label }
transcript-more-lines = { $count ->
    [one] … { $count } ligne de plus
   *[other] … { $count } lignes de plus
    }
transcript-earlier-lines = { $count ->
    [one] … { $count } ligne plus haut
   *[other] … { $count } lignes plus haut
    }
# Dit sous une sortie qu'un programme a colorée : combien de codes de couleur ont été retirés du
# texte sans être affichés, pour que l'on puisse encore voir qu'ils y étaient.
colour-codes-not-drawn = { $count ->
    [one] { $count } code de couleur non affiché
   *[other] { $count } codes de couleur non affichés
    }
transcript-unchanged = { $count ->
    [one] … { $count } ligne inchangée
   *[other] … { $count } lignes inchangées
    }
transcript-waited = { $elapsed } auprès du modèle


## Relire la transcription

scroller-title = défilement
scroller-key-line = ligne haut/bas
scroller-key-half-page = demi-page   (aussi u / d)
scroller-key-full-page = page entière   (aussi ctrl-f / ctrl-b)
scroller-key-ends = début / fin   (aussi home / end)
scroller-key-prompts = invite précédente / suivante
scroller-key-search = rechercher, correspondance suivante/précédente
scroller-key-count = un nombre d'abord va autant de fois plus loin
scroller-key-search-run = lancer / supprimer, puis abandonner
scroller-key-expand = déplier ou replier le résultat d'un appel
scroller-key-editor = ouvrir la transcription dans $EDITOR
scroller-key-delegates = ouvrir les vues des délégués
scroller-key-this-list = cette liste
scroller-key-close = fermer le défilement   (aussi ctrl-c)
scroller-key-close-list = fermer cette liste
scroller-searching = Entrée pour rechercher  ·  Échap pour abandonner
scroller-no-matches = aucune correspondance
scroller-match-of = { $at } sur { $total }
scroller-search-keys = n suivant  ·  N précédent  ·  Échap efface  ·  q ferme
scroller-rows-below = { $count ->
    [one] { $count } ligne en dessous
   *[other] { $count } lignes en dessous
    }
scroller-footer = défilement
scroller-footer-keys = q ferme  ·  ? touches
scroller-footer-search = / rechercher


## Ce qu'une ligne commençant par une barre oblique peut être

command-status = Décrire cette session, ce qu'elle peut toucher, et ce qu'elle a dépensé
command-cost = Montrer ce que chaque tour de cette session a dépensé
command-context = Montrer ce qui remplit la fenêtre de contexte, par catégorie
command-limit = Montrer la limite de dépense de la session, la fixer en jetons ou en crédits, ou la retirer
command-request = Montrer la dernière requête envoyée au modèle, et l'origine de chacune de ses parties
command-model = Choisir avec quel modèle réfléchir
command-model-project = Choisir un modèle pour ce projet
command-model-project-clear = Effacer le modèle de ce projet
command-model-session = Choisir un modèle pour cette session seulement, sans rien enregistrer
command-model-session-clear = Effacer le modèle de cette session
command-theme = Choisir quel thème habille l'interface
command-effort = Choisir l'effort de réflexion avant de répondre
command-variant = Choisir un jeu d'options nommé que le modèle propose, les lister, ou abandonner le choix
command-advisor = Nommer le modèle que le planificateur peut consulter, dire lequel, ou abandonner le choix
command-image-model = Choisir le modèle de génération d'images, ou le désactiver
command-style = Choisir la manière dont le planificateur répond : lister les styles, en choisir un, ou effacer le choix
command-mode = Garder une compétence appliquée à chaque tour : lister, choisir ou quitter
session-mode-set = la compétence { $skill } est en vigueur dès le prochain tour, jusqu'à ce que vous la quittiez avec /mode off
session-mode-in-force = mode : { $skill } ; disponibles : { $skills }
session-mode-none = aucun mode ; disponibles : { $skills }
session-mode-cleared = mode quitté
session-mode-unknown = aucune compétence nommée { $skill } ; disponibles : { $skills }
session-mode-resumed = cette session était dans le mode { $skill }, qui est de nouveau en vigueur
input-skill-mode = mode : { $skill }
command-config = Choisir le mode d'édition de la zone de saisie
command-language = Choisir la langue de l'interface au prochain démarrage, ou abandonner le choix
command-crash-reports = Dire si les rapports de plantage sont activés et pourquoi, ou les changer au prochain démarrage
command-add-dir = Ouvrir un autre répertoire et l'approuver pour cette session, ou en fermer un
command-reach = Retenir un répertoire ou un identifiant pour une commande, ou les lister et les retirer
command-sandbox = Afficher le mode du bac à sable, ou le changer
command-cd = Travailler désormais dans un autre répertoire, et l'approuver pour cette session
command-rename = Appeler cette conversation autrement
command-note = Noter quelque chose au dossier de la session, sans le mettre dans la conversation
command-branch = Copier cette session et continuer dans la copie, en gardant l'originale pour y revenir
command-issue = Dire pour quel ticket est cette session, l'afficher ou l'effacer
command-pr = Dire pour quelle pull request est cette session, l'afficher ou l'effacer
command-issues = Lister les tickets que cette session a nommés
command-prs = Lister les pull requests que cette session a nommées
command-compact = Résumer la conversation jusqu'ici, en gardant la partie récente
command-btw = Demander quelque chose à côté du travail, sans le mettre dans la conversation
command-recap = Résumer où en est cette session, sans le mettre dans la conversation
command-handoff = Démarrer une nouvelle session depuis un résumé modifiable, écrit pour la suite
command-commit-message = Rédiger un message de commit depuis les changements indexés dans la zone de saisie, à modifier
command-clear = Démarrer une nouvelle session ici, celle-ci restant reprenable
command-resume = Reprendre une autre session de ce répertoire, par identifiant ou dans une liste
command-background = Confier cette session à un processus en arrière-plan et la laisser tourner
command-forget-trust = Ne plus retenir que ce répertoire est approuvé, pour que les sessions suivantes ici demandent
command-loop = Renvoyer une consigne encore et encore, dire ce qui se répète, ou l'arrêter
command-after = Envoyer une consigne une seule fois, après un délai
command-goal = Continuer à travailler jusqu'à ce qu'une condition que vous fixez soit jugée remplie
command-watch = Surveiller un fichier, lister les veilles, ou en arrêter une par son numéro
command-jobs = Lister les tâches en arrière-plan de ce tour, et en arrêter une par son nom
command-panel = Afficher ou masquer le panneau d'informations à côté de la transcription
command-sidebar = Choisir les sections que le panneau d'informations affiche
command-diff = Lister les fichiers écrits par la session et afficher chaque modification de celui qui est sélectionné
command-todos = Afficher le plan en entier, chaque tâche avec son état
command-caffeinate = Garder l'ordinateur éveillé tant qu'un tour ou une boucle est en attente
command-voice = Mode vocal (on, off, mute, status) ou choix du fournisseur, du modèle, de la voix
voice-already-active = Le mode vocal est déjà actif (F8 pour couper le micro, F7 ou /voice off pour arrêter).
voice-already-off = Le mode vocal est déjà désactivé.
voice-unknown-option = Option /voice inconnue `{ $option }`. Utilisez : /voice [on | off | mute | talk | discard | status | provider | model | voice | voices | output]
voice-choice-set = Réglage vocal { $setting } défini sur { $value } pour le prochain démarrage vocal.
voice-choice-needs-value = Indiquez une valeur après /voice { $setting }.
voice-choice-refused = Réglage vocal inchangé : { $error }
voice-providers-listed = Fournisseurs vocaux : { $providers }
voice-voices-listed = Voix pour { $provider } : { $voices }
voice-outputs-listed = Modalités de sortie vocale : { $outputs }
voice-off-hint = Le mode vocal est désactivé. Lancez /voice ou appuyez sur F7 pour l'activer.
voice-muted = Microphone vocal coupé (F8 pour réactiver).
voice-unmuted = Microphone vocal réactivé.
voice-talk-started = Appuyer pour parler : à l écoute. Appuyez de nouveau sur F9 pour envoyer ce que vous avez dit.
voice-talk-sent = Appuyer pour parler : envoyé. Appuyez sur F9 pour reparler.
voice-talk-nothing-sent = Appuyer pour parler : rien n'a été enregistré, donc rien n'a été envoyé.
voice-talk-muted = Appuyer pour parler : le microphone est coupé. Appuyez sur F8 pour le réactiver, puis sur F9 pour parler.
voice-talk-connecting = Appuyer pour parler : connexion vocale en cours. Appuyez de nouveau sur F9 dans un instant.
voice-talk-not-manual = Appuyer pour parler est désactivé. Réglez voice.vadMode sur manual dans votre fichier de réglages, puis relancez /voice.
voice-talk-discarded = Appuyer pour parler : abandonné. Rien n'a été envoyé. Appuyez sur F9 pour reparler.
voice-discard-nothing-open = Appuyer pour parler : aucun tour n'est ouvert, il n'y a donc rien à abandonner. Appuyez sur F9 pour en commencer un.
voice-started = Mode vocal actif ({ $model }, voix : { $voice }). Parlez naturellement ; F8 coupe le micro, F7 ou /voice off arrête.
voice-started-push-to-talk = Mode vocal actif ({ $model }, voix : { $voice }). Appuyez sur F9 pour parler puis de nouveau pour envoyer ; F8 coupe le micro, F7 ou /voice off arrête.
voice-start-failed = Impossible de démarrer le mode vocal : { $error }
voice-stopped = Mode vocal arrêté.
voice-status-active = Mode vocal : { $state } (modèle : { $model }, voix : { $voice }, muet : { $muted })
voice-status-off = Mode vocal : désactivé (lancez /voice ou appuyez sur F7 pour l'activer).
voice-error = Erreur vocale : { $error }
voice-audio-unavailable = Le mode vocal a besoin d'un microphone et d'un haut-parleur en état de marche : { $error }. Le mode vocal est désactivé et cette session continue en texte ; saisissez un message, ou lancez /voice pour réessayer.
voice-heard = entendu pendant l'appel vocal
voice-said = dit par le modèle vocal
voice-connection-said = de la connexion vocale
voice-muted-yes = oui
voice-muted-no = non
command-redraw = Redessiner tout l'écran, pour un terminal qui a été effacé ou réinitialisé
command-thinking = Afficher ou masquer la réflexion du modèle à mesure qu'elle arrive
command-checkouts = Lister les copies gardées, en rapporter les fichiers, ou en supprimer une
command-schedule = Lister, ajouter, modifier, suspendre, reprendre, supprimer ou lancer des entrées planifiées
command-plan = Passer en mode plan, et commencer une tâche si vous en donnez une
command-manifest = Planifier une tâche en entier, vous montrer le plan, puis l'exécuter sans rien replanifier
command-agent = Exécuter l'une de vos définitions sur une tâche, par son nom
command-memory = Lister la mémoire de chaque définition et son état, ou en retirer ou rétablir une
command-init = Faire rédiger par le planificateur un AGENTS.md pour ce projet
command-review = Faire examiner par le planificateur des modifications locales ou une pull request
command-help = Poser une question sur bravebot, avec une réponse tirée de sa documentation
command-changelog = Afficher ce qui a changé dans cette version
command-export = Exporter la transcription de la session vers un fichier markdown
command-copy = Copier une réponse ; block copie un bloc de code, text les mots affichés
command-open = Lister les liens de la dernière réponse, et en ouvrir un par son numéro
command-undo = Rembobiner d'un tour et restaurer les fichiers qu'il a écrits
command-rewind = Lister les tours qu'un rembobinage peut atteindre, ou reculer d'autant
command-hunks = Lister les morceaux qu'a écrits le dernier tour, ou en remettre un comme il était avant le tour
command-exit = Partir


## Quand Entrée exécute une commande proposée pendant qu'un travail tourne

command-when-now = direct
command-when-queued = en file
command-when-either = direct/en file


## Pourquoi une commande tapée pendant un tour attend

# Dit sous le tour quand une commande rejoint la file. Le tour tient la conversation, l'espace de travail, le terminal et le réseau.
command-waits-for-the-turn = La commande { $command } attend la fin du tour : elle agit sur ce que le tour tient ou lance un tour.
# Une commande exécutée dès qu'elle est tapée, sauf si une ligne qui attend devant elle pourrait changer ce sur quoi elle agit. $line est cette ligne : une commande telle qu'elle a été tapée, ou ce qu'est la ligne quand ce n'est pas une commande.
command-waits-behind = La commande { $command } attend la fin du tour, derrière { $line }.
# Dit sous la boîte quand un clic sur une ligne du panneau d'information qui tient lieu de commande est fait pendant qu'une commande tapée par la personne s'exécute, ce qui ne lit aucune ligne tapée après elle.
command-waits-for-the-command = La commande { $command } attend la fin de la commande en cours.

## Where a skill offered after a slash was found

skill-from-project = (projet)
skill-from-user = (utilisateur)
skill-from-built-in = (intégré)
skill-from-mcp-server = (MCP { $alias })
skill-person-only = (vous seul)
skill-effort-not-a-level = { $skill } demande l'effort { $effort }, qui n'est aucun de { $levels }, donc ses tours gardent celui de cette session
skill-person-only-not-a-boolean = { $skill } donne à disable-model-invocation la valeur { $value }, qui n'est ni true ni false, donc elle n'est pas proposée au planificateur
skill-named-by-the-person = { $skill } est chargée parce que vous l'avez nommée
turn-named-skill-not-shown = { $skill } a été nommée mais n'a pas pu être montrée au planificateur
skill-asks-a-model = { $skill } demande { $model } pour le reste de ce tour
skill-asks-an-effort = { $skill } demande l'effort { $effort } pour le reste de ce tour
skill-effort-kept-for-account = { $skill } demande l'effort { $effort } pour le reste de ce tour, mais une session ChatGPT garde le niveau avec lequel elle a commencé, donc ce tour ne change pas
skill-model-needs-sign-in = { $skill } demande { $model }, qui exige d'abord une connexion, donc ses tours gardent le modèle de cette session
skill-model-refused = { $skill } demande { $model }, que cette machine ne demande pas, donc ses tours gardent le modèle de cette session : { $reason }
skill-model-kept-for-definition = { $skill } demande { $model }, mais ce tour reste sur le modèle que { $definition } a désigné
skill-model-substituted = { $skill } a demandé { $model } et a reçu la réponse d'un autre modèle
source-denied-by-rule = { $source } n'a pas été chargé : une règle deny de vos réglages le couvre
# Les skills de ~/.bravebot/skills qui n'ont pas été chargés parce que le chemin vers leur fichier passe
# par le répertoire de travail ou un répertoire ouvert à côté, où un tour peut écrire, et qu'aucun
# répertoire de skills du projet ne les offrait à leur place. ~/.bravebot/skills reste tel quel.
home-skills-reached-through-the-workspace =
    { $count ->
        [one] 1 skill de ~/.bravebot/skills n'a pas été chargé : le chemin vers son fichier passe par un répertoire où cette session peut écrire
       *[other] { $count } skills de ~/.bravebot/skills n'ont pas été chargés : le chemin vers leurs fichiers passe par un répertoire où cette session peut écrire
    }
# Le ~/.bravebot/AGENTS.md de la personne quand il n'a pas été lu, parce que le chemin vers le fichier passe
# par le répertoire de travail ou un répertoire ouvert à côté, où un tour peut écrire.
home-agents-file-reached-through-the-workspace = ~/.bravebot/AGENTS.md n'a pas été lu : le chemin vers ce fichier passe par un répertoire où cette session peut écrire
# Le même fichier quand le répertoire de travail est le répertoire personnel de la personne. La cause et le remède sont ceux de delegate-memory-in-home.
home-agents-file-in-working-directory = ~/.bravebot/AGENTS.md n'a pas été lu parce que le répertoire de travail de cette session est votre répertoire personnel. Lancez bravebot dans un répertoire de projet pour qu'il soit lu
# Les règles de la personne pour ce projet quand elles n'ont pas été lues, pour la même raison.
project-rules-reached-through-the-workspace = Les règles conservées dans ~/.bravebot pour ce projet n'ont pas été lues : le chemin vers elles passe par un répertoire où cette session peut écrire
# Les règles de la personne pour ce projet quand le fichier existe et n'a pas pu être lu.
project-rules-unreadable = Les règles conservées pour ce projet dans { $path } n'ont pas pu être lues : { $reason }
# La raison donnée quand la politique de confiance, et non le disque, a écarté les règles.
project-rules-policy-refused = la politique de confiance l'a refusé
project-rules-dangling-link = c'est un lien qui ne mène nulle part
# Les définitions de ~/.bravebot/agents qui n'ont pas été chargées, pour la même raison.
home-definitions-reached-through-the-workspace =
    { $count ->
        [one] 1 définition de délégué de ~/.bravebot/agents n'a pas été chargée : le chemin vers son fichier passe par un répertoire où cette session peut écrire
       *[other] { $count } définitions de délégué de ~/.bravebot/agents n'ont pas été chargées : le chemin vers leurs fichiers passe par un répertoire où cette session peut écrire
    }
reference-bad-alias = la référence { $alias } n'a pas été utilisée : un alias ne peut pas être vide ni contenir /, espaces, accents graves ou virgules
reference-repository-not-fetched = la référence { $alias } n'a pas été utilisée : une entrée qui nomme un dépôt n'est pas récupérée, donnez-lui un chemin
reference-no-path = la référence { $alias } n'a pas été utilisée : elle ne nomme aucun répertoire
reference-not-opened = la référence { $alias } n'a pas été ouverte : { $problem }
import-too-deep = { $import } n'a pas été importé : les imports sont trop imbriqués ou trop nombreux
import-cycle = { $import } n'a pas été importé : un fichier au-dessus l'importe déjà
import-not-loaded = { $import } n'a pas été importé : il est hors de ce projet, illisible ou non approuvé


## Ce que la session répond

session-resumed = session reprise : { $title }
session-renamed = renommée en { $title }
session-rename-needs-a-name = /rename demande un nom, comme /rename le bug de l'analyseur
session-rename-needs-something = /rename demande un nom qui contienne quelque chose
session-note-added = note ajoutée au tour { $turn }, dans le dossier seulement : le planificateur ne la reçoit pas
session-note-needs-text = /note demande la note, comme /note le mauvais fichier a été modifié ici
session-note-not-recorded = note non ajoutée : cette session n'écrit aucun dossier, la note ne serait gardée nulle part
session-note-listed = tour { $turn } : { $text }
# Ce que répondent /issue et /pr. Une valeur refusée n'est pas répétée, car elle peut contenir un
# caractère de contrôle.
session-issue-is = cette session est pour { $url }. /issue clear l'enlève
session-pull-request-is = la pull request de cette session est { $url }. /pr clear l'enlève
session-issue-none = aucun ticket n'est fixé. /issue <url> en fixe un
session-pull-request-none = aucune pull request n'est fixée. /pr <url> en fixe une
session-issue-set = cette session est pour { $url }
session-pull-request-set = la pull request de cette session est { $url }
session-issue-cleared = le ticket est effacé
session-pull-request-cleared = la pull request est effacée
session-issue-refused =
    /issue prend un seul lien http ou https sur une ligne, en ASCII sans espace, comme
    /issue https://github.com/brave/bravebot/issues/1. Rien n'a été fixé
session-pull-request-refused =
    /pr prend un seul lien http ou https sur une ligne, en ASCII sans espace, comme
    /pr https://github.com/brave/bravebot/pull/1. Rien n'a été fixé
session-cleared = effacée : une nouvelle session, la précédente restant reprenable
# Laissé dans la transcription par /branch, qui a déplacé la session sur une copie d'elle-même.
session-branched =
    dupliquée : cette session est maintenant une copie, { $title }. L'originale est restée telle
    quelle. Pour y revenir, lancez `bravebot --resume { $id }` dans { $directory }
session-rewound = session rembobinée avant le tour { $turn }
session-rewound-partly =
    session rembobinée avant le tour { $turn }, mais ces fichiers gardent ce qui a été
    écrit : { $paths }
session-nothing-to-undo = rien à annuler dans cette session
session-rewind-points = un rembobinage revient à l'un de ceux-ci, restaurant chaque ligne jusqu'à lui :
session-rewind-point =
    { $turns } en arrière : avant le tour { $turn }, { $asked }, restaure { $paths }
session-rewind-point-wrote-nothing =
    { $turns } en arrière : avant le tour { $turn }, { $asked }, aucun fichier à restaurer
session-rewind-needs-a-number = /rewind demande un nombre de tours, comme /rewind 2
session-rewind-goes-no-further =
    { $kept ->
        [one] cette session peut reculer d'un tour, pas plus
       *[other] cette session peut reculer de { $kept } tours, pas plus
    }
session-rewind-uncovered = Des changements peuvent subsister. Non couvert en entier : { $causes }.
session-rewind-cause-command = commandes
session-rewind-cause-hook = hooks
session-rewind-cause-scratch = écritures temporaires
session-rewind-cause-server = serveurs de langage
session-rewind-cause-desktop = tours du bureau
session-rewind-cause-checkout = copies de travail des délégués
session-rewind-cause-backup = sauvegardes indisponibles
session-rewind-cause-unknown = couverture inconnue
# Affiché après la ligne d'un morceau qui n'a pas de terminateur, ce que seule la dernière ligne d'un
# fichier peut avoir.
diff-no-final-newline = [pas de fin de ligne à la fin du fichier]
# Ce que dit /hunks. Un morceau est une suite de lignes modifiées dans un fichier qu'a écrit le
# dernier tour.
session-hunks-heading = le tour { $turn } a écrit ces morceaux. /hunks <numéro> en remet un, et laisse le reste du fichier
session-hunks-wrote-nothing = le tour { $turn } n'a écrit aucun fichier, donc il n'y a aucun morceau à remettre
# Un morceau : la ligne où il commence dans le fichier tel qu'il est maintenant, et combien de lignes
# il a ajoutées et supprimées.
session-hunk-row = à partir de la ligne { $line } : { $added }, { $removed }
# Un morceau qui ne fait que supprimer des lignes n'en a aucune qui lui soit propre dans le fichier
# tel qu'il est maintenant, donc la ligne qui le précède le situe.
session-hunk-row-after = après la ligne { $line } : { $removed }
session-hunk-row-at-start = au début du fichier : { $removed }
session-hunk-added =
    { $count ->
        [0] aucune ligne ajoutée
        [one] 1 ligne ajoutée
       *[other] { $count } lignes ajoutées
    }
session-hunk-removed =
    { $count ->
        [0] aucune ligne supprimée
        [one] 1 ligne supprimée
       *[other] { $count } lignes supprimées
    }
# Un fichier qu'a écrit le dernier tour et qui n'a aucun morceau à lister, et pourquoi.
session-hunks-left-row = { $path } : { $why }
session-hunks-left-created = le tour l'a créé, donc on ne peut pas en extraire un morceau. /undo le supprime, avec le reste du tour
session-hunks-left-not-kept = ce qu'il contenait avant le tour n'a pas été conservé, donc il ne reviendra pas en arrière
session-hunks-left-untrusted =
    son contenu n'est pas approuvé, donc il n'est pas comparé. Seul /undo le remet, avec le reste du tour
session-hunks-left-not-text = ce n'est pas du texte
session-hunks-left-too-different = il a tellement changé que ses morceaux ne peuvent pas être alignés
session-hunks-left-outside = il ne se résout plus à l'intérieur du projet, donc il n'est pas lu
session-hunks-left-protected = il est, ou mène maintenant à, un nom pour lequel une écriture serait demandée, et cela n'a pas été approuvé ici, donc il n'est pas écrit
session-hunks-left-unreadable = il a disparu, n'est pas un fichier, ou est plus grand que ce qu'un rembobinage conserve
session-hunks-left-as-it-was = il contient ce qu'il contenait avant le tour
session-hunk-put-back = morceau { $number } de { $path } remis comme il était avant le tour { $turn }
session-hunk-not-put-back = le morceau { $number } de { $path } n'a pas été remis : { $why }
session-hunk-changed =
    { $path } ne contient plus le morceau { $number } tel qu'il a été listé, donc rien n'a été écrit.
    /hunks liste ce qu'il contient maintenant
session-hunk-failed =
    l'écriture de { $path } a échoué, donc il peut contenir une partie de la modification et n'est pas approuvé : { $problem }
session-hunks-unavailable = /hunks n'a pas pu commencer : { $problem }
session-hunks-needs-a-number = /hunks demande le numéro d'un morceau qu'il a listé, comme /hunks 2
session-hunks-more =
    { $count ->
        [one] 1 morceau de plus n'est pas listé. /undo le remet, avec le reste du tour
       *[other] { $count } morceaux de plus ne sont pas listés. /undo les remet, avec le reste du tour
    }
session-hunks-uncovered = la liste peut manquer des modifications. Couverture incomplète : { $causes }.
session-hunks-list-first = listez d'abord les morceaux avec /hunks, puis remettez-en un par son numéro
session-hunks-turn-moved =
    la session a eu un autre tour depuis cette liste. /hunks liste les morceaux du dernier
session-hunk-no-such =
    { $hunks ->
        [0] il n'y a pas de morceau { $number } ; la dernière liste n'en avait aucun
        [one] il n'y a pas de morceau { $number } ; la dernière liste avait 1 morceau
       *[other] il n'y a pas de morceau { $number } ; la dernière liste avait { $hunks } morceaux
    }
session-exported = transcription exportée vers { $path }
session-export-failed = impossible d'exporter la transcription : { $problem }
session-copy-needs-a-number = /copy demande de combien de réponses reculer, comme /copy 2
session-copy-no-reply = cette session n'a aucune réponse à copier
session-copy-goes-no-further =
    { $replies ->
        [one] cette session a une seule réponse, /copy ne peut donc pas reculer plus loin
       *[other] cette session a { $replies } réponses, /copy ne peut donc pas reculer de plus de { $replies }
    }
session-copy-block-needs-a-number = /copy block demande de combien de blocs reculer, comme /copy block 2
session-copy-no-block = les réponses de cette session ne contiennent aucun bloc de code à copier
session-copy-block-goes-no-further =
    { $blocks ->
        [one] les réponses de cette session ont un seul bloc de code, /copy block ne peut donc pas reculer plus loin
       *[other] les réponses de cette session ont { $blocks } blocs de code, /copy block ne peut donc pas reculer de plus de { $blocks }
    }
session-copy-failed = impossible de copier la réponse dans le presse-papiers
copied-to-clipboard = { $count ->
    [one] { $count } caractère dans le presse-papiers
   *[other] { $count } caractères dans le presse-papiers
    }
copied-from-panel = { $count ->
    [one] { $count } caractère dans le presse-papiers, depuis le panneau
   *[other] { $count } caractères dans le presse-papiers, depuis le panneau
    }
copied-from-box = { $count ->
    [one] { $count } caractère dans le presse-papiers, depuis la zone de saisie
   *[other] { $count } caractères dans le presse-papiers, depuis la zone de saisie
    }
copied-from-status = { $count ->
    [one] { $count } caractère dans le presse-papiers, depuis la ligne d'état
   *[other] { $count } caractères dans le presse-papiers, depuis la ligne d'état
    }
copied-from-offered = { $count ->
    [one] { $count } caractère dans le presse-papiers, depuis la liste sous la zone de saisie
   *[other] { $count } caractères dans le presse-papiers, depuis la liste sous la zone de saisie
    }
copied-from-footer = { $count ->
    [one] { $count } caractère dans le presse-papiers, depuis le pied de page
   *[other] { $count } caractères dans le presse-papiers, depuis le pied de page
    }
session-add-dir-needs-a-path = /add-dir demande un répertoire, comme /add-dir ~/notes
session-directory-added = { $directory } ajouté, et approuvé pour cette session
session-directory-ends-checkouts = { $directory } contient le répertoire de travail, donc aucun délégué n'obtient de copie de travail tant qu'il est ouvert ; /add-dir close { $directory } y met fin
session-close-dir-needs-a-path = /add-dir close demande un répertoire, comme /add-dir close ~/notes
session-directory-withdrawn = { $directory } fermé, et n'est plus approuvé ; rouvrez-le avec /add-dir { $directory }
session-directory-not-closed = impossible de fermer { $directory } : { $problem }
session-cd-needs-a-path = /cd demande un répertoire, comme /cd ~/projets/autre
session-directory-changed = travail désormais dans { $directory }, et approuvé pour cette session
# Dit quand la personne a gardé un hôte pour les récupérations du reste de la session.
session-fetch-host-kept = récupération depuis { $host } sans demander pour le reste de cette session, jusqu'à ce que le modèle lise quoi que ce soit de privé
# Le mode où se trouvait la personne, retiré par une couche de réglages du répertoire où elle est allée.
session-bypass-made-unreachable = permissions.bypassUnreachable est défini ici : le contournement est désactivé et la session demande de nouveau
# Dit quand /sandbox a quitté off alors que la session acceptait les exécutions, qui ne répond qu'aux lignes que le bac à sable ne confine pas.
session-accept-runs-left-for-the-sandbox = les programmes sont de nouveau confinés : la session n'accepte plus les exécutions et demande de nouveau
session-bg-auto = /bg est refusé en mode automatique, car une session que personne ne regarde n'a personne à qui poser la question lorsque le classificateur ne l'autorise pas. Passez d'abord dans un autre mode, ou utilisez une exécution unique.
session-bg-bypass = /bg est refusé en contournement, car une session que personne ne surveille ne tourne pas dans un mode qui répond à toutes les questions. Changez de mode d'abord, ou utilisez une exécution ponctuelle.
session-bg-accept-runs = /bg est refusé quand les exécutions sont acceptées, car personne ne verrait les commandes qu'une session que personne ne surveille a lancées sans demander. Changez de mode d'abord, ou utilisez une exécution ponctuelle.
session-bg-option-lost = /bg est refusé, car cette session a été démarrée avec { $flag }, que la session en arrière-plan ne reçoit pas. Démarrez une session sans cette option pour utiliser /bg.
session-bg-sandbox-moved = /bg est refusé, car /sandbox a placé cette session en mode { $mode }, et une session en arrière-plan démarre en mode { $settled }. Lancez /sandbox { $settled } d'abord pour utiliser /bg.
session-bg-keeps-nothing-running = /bg est refusé tant qu'une boucle, un objectif ou une surveillance est en cours, car la session en arrière-plan ne l'exécuterait pas. Arrêtez-le d'abord.
session-bg-nothing-recorded = /bg confie l'enregistrement de la session, et celle-ci n'en a pas encore. Envoyez d'abord une invite.
session-bg-incognito = /bg est refusé dans une session incognito, qui n'écrit aucun enregistrement à confier.
# Dit une fois par répertoire qui était ouvert et ne l'est plus, pour que personne ne l'apprenne
# en se voyant refuser un fichier lisible une minute plus tôt.
session-directory-closed = { $directory } fermé ; rouvrez-le avec /add-dir { $directory }
session-directory-not-changed = impossible de passer à { $directory } : { $problem }
session-permission-rule-ignored = règle de permission ignorée dans settings.json : { $problem }
session-permission-rule-partly-read = une règle de permission de settings.json s'applique telle qu'elle est écrite : { $problem }
session-model-pick-refused = { $model }, choisi avec /model, est ignoré : { $reason }
session-model-pick-set-aside = { $model }, choisi avec /model, est ignoré car aucun service configuré ne le sert
session-permission-allow-ignored =
    la règle allow { $rule } de { $path } n'est pas accordée : une règle allow répond à une invite,
    le fichier d'un projet la propose donc et c'est vous qui l'accordez
session-settings-named-withheld =
    { $path } est nommé par --settings et se trouve dans un répertoire où une étape peut écrire, ce que cette plateforme ne peut pas lui interdire : il est donc lu comme le fichier d'une copie de travail : ses règles allow, son mode sandbox et run.network, ainsi que toute autre clé qu'un tel fichier ne peut pas définir, sont ignorés (nommez un fichier hors des répertoires de travail et ajoutés pour accorder)
session-permission-allow-granted-before =
    la règle allow { $rule } de { $path } est accordée : vous l'avez accordée à ce projet
    auparavant ; cette réponse est conservée dans { $record }
session-permissions-skipped =
    --dangerously-skip-permissions : rien ne sera demandé avant une écriture, une commande, ou la
    lecture d'un fichier que personne n'a approuvé. shift-tab pour changer
session-directory-not-added = impossible d'ajouter { $directory } : { $problem }
# La raison donnée pour un nom relatif à un répertoire de travail dont le nom n'est pas du texte.
# Aucun texte ne désigne ce répertoire, donc aucun chemin n'en est fait.
session-directory-root-not-text = le nom du répertoire de travail n'est pas du texte, donc un nom relatif à celui-ci ne peut pas être résolu ; donnez le chemin complet
session-scratch-unavailable = aucun répertoire temporaire pour cette session : { $problem }
session-using-model = utilise { $model }
session-using-model-from = utilise { $model } via { $service }
session-signing-in =
    connexion à AWS ; suivez les instructions ci-dessous, cela reprend une fois terminé
sign-in-again-explained =
    AWS a refusé les identifiants, la requête n’a donc pas été envoyée ; la connexion lance cette commande, puis l’envoie :
session-context-budget = compactage au-delà de { $budget } jetons, selon ce que ce modèle annonce
session-models-unavailable = impossible de lister les modèles : { $problem }
# Dit à l'ouverture du sélecteur quand une connexion ChatGPT est enregistrée et que sa liste n'a pas pu
# être obtenue. Le premier concerne un fichier de connexion illisible quand une entrée des réglages nomme
# les modèles, ce qui n'offre aucune ligne. Le deuxième concerne une liste qui n'a pas pu être obtenue,
# où le sélecteur montre la liste intégrée. Le troisième concerne une liste refusée par un code qui
# désigne le compte, où se reconnecter ne change rien.
session-chatgpt-models-unreadable = impossible de lister les modèles du compte ChatGPT ; réessayez ou reconnectez-vous avec bravebot auth login chatgpt, ou nommez-en un, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model chatgpt/<modèle>`
session-chatgpt-models-compiled = impossible de lister les modèles du compte ChatGPT, donc /model montre une liste intégrée qui peut nommer un modèle que le compte ne peut pas utiliser ; réessayez ou reconnectez-vous avec bravebot auth login chatgpt, ou nommez-en un, comme dans `bravebot -i "<invite>" --model chatgpt/<modèle>` ou `bravebot "<tâche>" --model chatgpt/<modèle>`
session-chatgpt-models-refused = impossible de lister les modèles du compte ChatGPT : { $refusal }
session-xai-models-unreadable = impossible de lister les modèles du compte xAI ; réessayez ou reconnectez-vous avec bravebot auth login xai, ou nommez-en un, comme dans `bravebot -i "<invite>" --model xai/<modèle>` ou `bravebot "<tâche>" --model xai/<modèle>`
# Dit à l'ouverture du sélecteur quand une passerelle dont les réglages ne nomment aucun modèle n'a pas pu
# être interrogée sur sa liste, donc aucun de ses modèles n'est proposé. Une passerelle dont la clé manque
# n'est pas interrogée et n'est pas signalée ici.
session-gateway-models-unreadable = impossible de lire la liste des modèles de { $gateway }, donc aucun de ses modèles n'est proposé ; réessayez, ou nommez-en un, comme dans `bravebot -i "<invite>" --model { $id }/<modèle>` ou `bravebot "<tâche>" --model { $id }/<modèle>`
session-theme-set = thème { $theme }
session-no-such-theme = aucun thème nommé { $theme } ; essayez /theme pour la liste
session-editing-vi = édition à la manière de vi ; échap pour les commandes, i pour écrire
session-editing-ordinary = édition avec les flèches et les raccourcis readline
session-usage-ping-on = signal d'usage activé : un décompte par jour envoyé à Brave, qui n'identifie personne
session-usage-ping-off = signal d'usage désactivé : rien n'est envoyé
session-usage-ping-locked = signal d'usage désactivé ({ $reason }), donc non modifiable ici
session-tip-of-the-day-on = conseil du jour activé : affiché sur l'écran d'accueil
session-tip-of-the-day-off = conseil du jour désactivé : masqué sur l'écran d'accueil
session-tip-of-the-day-unsaved-on = conseil du jour activé pour cette session uniquement (le réglage n'a pas pu être enregistré)
session-tip-of-the-day-unsaved-off = conseil du jour désactivé pour cette session uniquement (le réglage n'a pas pu être enregistré)
session-effort-set = réflexion à { $effort }
session-model-session-cleared = modèle de session effacé ; utilisation de { $model }
session-model-session-not-set = aucun modèle de session n'est défini
session-model-project-cleared = modèle de projet effacé ; utilisation de { $model }
session-model-project-not-set = aucun modèle de projet n'est défini
session-model-project-not-removed = modèle de projet effacé pour cette session ; le modèle de projet enregistré n'a pas pu être supprimé et revient au prochain démarrage ; utilisation de { $model }
session-effort-session-cleared = effort de session effacé ; réflexion à { $effort }
session-effort-session-cleared-unset = effort de session effacé ; réflexion décidée par le service
session-effort-session-not-set = aucun effort de session n'est défini
session-effort-project-cleared = effort de projet effacé ; réflexion à { $effort }
session-effort-project-cleared-unset = effort de projet effacé ; réflexion décidée par le service
session-effort-project-not-set = aucun effort de projet n'est défini
session-effort-project-not-removed = effort de projet effacé pour cette session ; l'effort de projet enregistré n'a pas pu être supprimé et revient au prochain démarrage
session-model-blocked-by-session = un modèle de session est actif ; exécutez d'abord /model session clear
session-model-blocked-by-project = un modèle de projet est actif ; exécutez d'abord /model project clear
session-model-blocked-by-session-and-project = un modèle de session et un modèle de projet sont actifs ; exécutez d'abord /model session clear et /model project clear
session-effort-blocked-by-session = un effort de session est actif ; exécutez d'abord /effort session clear
session-effort-blocked-by-project = un effort de projet est actif ; exécutez d'abord /effort project clear
session-effort-blocked-by-session-and-project = un effort de session et un effort de projet sont actifs ; exécutez d'abord /effort session clear et /effort project clear
session-effort-unset = réflexion laissée au service
session-language-in-use = l'interface est en { $language } ; catalogues : { $available } ; /language <tag> enregistre un choix pour le prochain démarrage et /language auto l'abandonne
session-language-saved = choix enregistré : { $language }
session-language-set = l'interface sera en { $language } à partir du prochain démarrage, sauf si BRAVEBOT_LOCALE est définie, car elle répond en premier
session-language-auto = l'interface suivra le fichier de réglages et l'environnement à partir du prochain démarrage
session-language-not-saved = cette session ne peut pas conserver de choix, la langue reste donc inchangée
session-no-such-language = aucun catalogue pour { $language } ; les catalogues sont { $available }
session-crash-reports-on = les rapports de plantage sont activés : si bravebot plante, un rapport est envoyé à Brave au démarrage suivant ; /crash-reports off les désactive à partir du prochain démarrage
session-crash-reports-off-by-person = les rapports de plantage sont désactivés dans votre fichier de réglages ; /crash-reports on les active à partir du prochain démarrage
session-crash-reports-off-by-environment = les rapports de plantage sont désactivés par { $variable } dans l'environnement, qui répond avant votre fichier de réglages
session-crash-reports-off-by-admin = les rapports de plantage sont désactivés par les réglages gérés de votre administrateur, qui répondent avant votre fichier de réglages
session-crash-reports-incognito = les rapports de plantage sont désactivés : cette session n'a pas de répertoire d'état (session privée) où garder un rapport
session-crash-reports-refused-environment = rien n'a été enregistré : { $variable } dans l'environnement désactive les rapports de plantage et répond avant votre fichier de réglages
session-crash-reports-refused-admin = rien n'a été enregistré : les réglages gérés de votre administrateur désactivent les rapports de plantage et répondent avant votre fichier de réglages
session-crash-reports-refused-incognito = rien n'a été enregistré : cette session n'a pas de répertoire d'état (session privée) où garder un choix
session-crash-reports-saved-on = enregistré : les rapports de plantage sont activés à partir du prochain démarrage
session-crash-reports-saved-off = enregistré : les rapports de plantage sont désactivés à partir du prochain démarrage ; cette session peut encore écrire un rapport jusqu'à sa fin
session-crash-reports-unsaved = rien n'a été conservé : votre fichier de réglages n'est pas un document de réglages, crashReports n'a donc pas été écrit
session-crash-reports-no-directory = rien n'a été conservé : il n'y a pas de répertoire où garder votre fichier de réglages
session-crash-reports-usage = /crash-reports prend on ou off, ou rien pour dire si les rapports sont activés ; { $word } ne change rien
session-crash-reports-sending = cette session envoie des rapports de plantage
session-crash-reports-not-sending = cette session n'envoie aucun rapport de plantage : cette version n'a pas d'adresse où les envoyer, ou ils étaient désactivés à son démarrage
session-no-such-effort = aucun niveau d'effort nommé { $effort } ; essayez /effort pour la liste
session-effort-not-read = ce modèle ne lit aucun niveau d'effort ; les requêtes n'en portent pas
session-effort-kept-for-account = une session ChatGPT garde le niveau d'effort avec lequel elle a commencé, { $began }, donc { $chosen } s'applique à partir de la session suivante, que /clear commence
session-effort-kept-for-account-this-session = une session ChatGPT garde le niveau d'effort avec lequel elle a commencé, { $began }, donc { $chosen } s'applique à partir de /clear, qui commence la session ChatGPT suivante, et n'est pas enregistré
session-variant-set = les requêtes vers ce modèle portent la variante { $variant } dès le prochain tour
session-variant-dropped = aucune variante ; les requêtes ne portent que les options propres du modèle
session-variant-in-force = la variante { $variant } est active ; ce modèle propose { $names }
session-variant-listed = aucune variante n'est active ; ce modèle propose { $names }
session-variant-none-offered = { $model } ne propose aucune variante
session-no-such-variant = ce modèle n'a pas de variante nommée { $variant } ; il propose { $names }
session-advisor-set = le planificateur peut consulter { $model } dès le prochain tour, ce qui dépense les jetons de ce modèle
session-advisor-in-force = le planificateur peut consulter { $model }
session-advisor-none = aucun conseiller ; essayez /advisor suivi d'un nom de modèle
session-style-set = réponses dans le style { $style } dès le prochain tour
session-style-in-force = style : { $style } ; disponibles : { $styles }
session-style-none = aucun style ; disponibles : { $styles }
session-style-set-but-replaced = style { $style } choisi, mais --system-prompt fournit l'ouverture pour cette exécution, il ne se verra donc pas
session-style-cleared = style effacé
session-style-unknown = aucun style nommé { $style } ; disponibles : { $styles }
session-advisor-dropped = conseiller abandonné
session-advisor-dropped-setting-remains = conseiller abandonné ; le réglage advisorModel nomme encore { $model }
session-advisor-nothing-serves = rien n'est configuré pour répondre à { $model } ; il ne peut donc pas conseiller
session-advisor-needs-sign-in = { $model } exige d'abord une connexion ; il ne peut donc pas conseiller
session-image-model-set = la génération d'images utilise désormais { $model }
session-image-model-set-for-session = la génération d'images utilise { $model } pour cette session seulement
session-image-model-off = génération d'images désactivée pour cette session
session-image-model-off-setting-remains = génération d'images désactivée pour cette session ; le réglage imageModel nomme encore { $model }
session-image-model-not-supported = { $model } n'utilise pas un fournisseur à clé API de style OpenAI pour la génération d'images
session-image-model-save-failed = la génération d'images utilise { $model } pour cette session, mais l'enregistrement de ~/.bravebot/settings.json a échoué : { $problem }
session-image-model-settings-not-document = settings.json ne contient pas un objet JSON valide
session-image-model-settings-too-large = settings.json dépasse la taille acceptée par le lecteur de réglages
session-image-model-settings-changed = settings.json a changé avant de pouvoir être enregistré
session-image-model-settings-write-failed = impossible d'écrire settings.json : { $error }
session-image-model-home-not-found = impossible de trouver le répertoire ~/.bravebot
session-trusting = { $directory } approuvé
session-trusting-as-left = { $directory } approuvé (comme cette session l'avait laissé)
session-trusting-unasked =
    { $directory } approuvé (--dangerously-skip-permissions, la question ne vous a pas été posée)
session-trusting-kept =
    { $directory } approuvé (vous l'avez approuvé { $when } ; /forget-trust pour que la question soit reposée)
session-trusting-kept-root =
    { $directory } approuvé, dans { $root } (vous avez approuvé { $root } { $when } ; /forget-trust pour que la question soit reposée)
session-trust-kept =
    { $directory } approuvé, et les sessions démarrées ici plus tard ne demanderont plus ; /forget-trust revient dessus
session-trust-not-kept =
    { $directory } approuvé pour cette session seulement : la réponse n'a pas pu être écrite dans { $path }, la prochaine session ici demandera donc
session-trust-forgotten =
    la prochaine session démarrée dans { $directory } demandera s'il faut l'approuver ; celle-ci garde sa réponse, et /clear en démarre une qui demande
session-trust-forgotten-root =
    la prochaine session démarrée dans { $directory } ou ailleurs dans { $root } demandera s'il faut l'approuver ; celle-ci garde sa réponse, et /clear en démarre une qui demande
session-trust-nothing-to-forget = aucune réponse n'est retenue pour { $directory }, il n'y a donc rien à oublier
session-trust-not-forgotten = la réponse retenue dans { $path } n'a pas pu être supprimée : { $error }
session-trust-forget-incognito =
    une session incognito ne change rien sur le disque, toute réponse retenue pour ce répertoire reste donc dans { $path }
session-not-trusting =
    ce répertoire n'est pas approuvé ; chaque écriture vous sera montrée
session-vouched-for = { $path } approuvé pour cette session
session-exposed = { $path } montré au modèle jusqu'à la fin de cette session ou un changement de répertoire, identifiant compris
session-vetting-on =
    une vérification qui ne trouve rien donnera désormais le contenu au modèle sans vous
    demander (~/.bravebot/vetting)
session-vetting-in-force =
    une vérification qui ne trouve rien donne le contenu au modèle sans vous demander
session-vetting-in-bypass =
    Le contournement est actif avec la vérification automatique. Le contenu qu'une vérification juge dangereux ou ne peut pas évaluer est refusé sans vous demander.
vetting-kept-back =
    la vérification automatique a retenu ceci : le contournement ne demande rien à personne et refuse ce qu'une vérification juge dangereux ou ne peut pas évaluer. Quitter le contournement vous poserait la question. Pour désactiver la vérification automatique, écrivez off dans ~/.bravebot/vetting et ne passez pas --vet
update-available =
    une version plus récente de bravebot est disponible (celle-ci est { $running }) ; pour la
    mettre à jour : { $command }
update-how = pour mettre à jour : { $command }
update-apply-unverified =
    update --apply ne met à jour que la copie /usr/bin/bravebot qu'apt ou dnf confirme avoir
    installée et trouve inchangée. Cela n'a pas été confirmé pour cette copie, rien n'a donc été
    exécuté. `bravebot update` affiche comment la mettre à jour, s'il existe une commande
update-apply-needs-a-terminal = update --apply demande avant d'exécuter quoi que ce soit, il lui faut donc un terminal
update-apply-question =
    { $manager } confirme avoir installé la copie en cours, { $path }. Exécuter { $commands } maintenant ? [y/N]
update-apply-declined = non confirmé, rien n'a été exécuté
update-apply-failed = la mise à jour s'est arrêtée car cette commande a échoué : { $command }
update-not-installed-by-us =
    il n'y a pas de commande de mise à jour pour cette copie : elle n'a été installée ni par le
    paquet npm, ni par le script d'installation, ni par Homebrew, WinGet, apt ou dnf. Une version
    compilée depuis les sources se met à jour en récupérant les sources et en recompilant.
crash-reports-notice =
    si bravebot plante, un rapport est envoyé à Brave au lancement suivant. Il contient la version,
    votre système d'exploitation et la ligne du code source de bravebot qui a échoué, jamais vos
    invites, vos fichiers ni vos clés. Pour l'éviter, lancez /crash-reports off, mettez crashReports
    à false dans votre fichier de réglages, ou définissez BRAVEBOT_CRASH_REPORTS=0.
acp-command-compact = raccourcit la conversation
acp-command-compact-hint = ce qu'il faut garder en priorité (facultatif)
acp-command-status = affiche l'état de la session
usage-ping-notice =
    une fois par jour, bravebot envoie à Brave un signal d'utilisation anonyme : la version, votre
    système d'exploitation, la façon dont bravebot a été installé, l'interface et le type de service
    que vous utilisez, si vous avez premium, et s'il s'agit de votre première utilisation du jour, de
    la semaine et du mois. Il ne contient jamais vos invites, vos fichiers ni vos clés. Pour le
    désactiver, utilisez /config, mettez usagePing à false dans votre fichier de réglages, ou
    définissez BRAVEBOT_USAGE_PING=0.
session-started-server = serveur de langage { $language } actif pour cette session ({ $program })
session-offered-tools =
    { $count ->
        [one] l'outil de { $alias } est proposé au modèle
       *[other] les { $count } outils de { $alias } sont proposés au modèle
    }
session-stands-for-tool = { $tool } appelé sans demander dans ce projet
session-answered-already = déjà répondu : { $question }
session-question-timed-out = { $seconds ->
    [one] une question a été fermée après { $seconds } seconde sans touche pressée, et le planificateur a été informé que vous êtes peut-être absent
   *[other] une question a été fermée après { $seconds } secondes sans touche pressée, et le planificateur a été informé que vous êtes peut-être absent
    }
session-something-was-refused =
    un contrôle de la politique a refusé quelque chose pendant ce tour
session-refusals-left =
    { $count ->
        [one] le tour s'est terminé avec un appel refusé resté sans suite. Refusé : { $first }
       *[other] le tour s'est terminé avec { $count } appels refusés restés sans suite. Premier refus : { $first }
    }
session-model-substituted =
    { $asked } n'a pas été servi : l'adresse a répondu avec { $served }. Lancez
    `bravebot doctor` si un abonnement était attendu.
session-error = erreur : { $problem }
session-no-output = aucune sortie
shell-kept-private = saisie avec !!, cette sortie n'a pas été envoyée au modèle
shell-stopped-not-sent = ce qu'elle a affiché avant de s'arrêter n'a pas été envoyé au modèle

## Pourquoi un tour a échoué

failure-unauthorized = le service a refusé les identifiants
# Dit pour un 402 et pour un refus de facturation, avec le statut après.
failure-billing = le compte derrière la clé n'a plus de crédit ou a atteint une limite de dépenses
failure-rate-limited = le service a demandé moins de requêtes
failure-rate-limited-for =
    { $minutes ->
        [one] le service a demandé moins de requêtes, et une attente d'environ 1 minute
       *[other] le service a demandé moins de requêtes, et une attente d'environ { $minutes } minutes
    }
failure-unavailable = le service n'a pas pu répondre
failure-refused = le service a rejeté la requête
failure-refused-in-reply-invalid-request = le service a indiqué dans sa réponse, sans statut HTTP, que la requête n'était pas valide
failure-refused-in-reply-too-large = le service a indiqué dans sa réponse, sans statut HTTP, que la requête était trop volumineuse
failure-refused-in-reply-not-found = le service a indiqué dans sa réponse, sans statut HTTP, que ce que la requête désignait est introuvable
failure-refused-in-reply-declined = le service a refusé, dans sa réponse et sans statut HTTP, d'écrire la réponse
failure-refused-in-reply-context-full = la conversation a rempli la fenêtre du modèle pendant l'écriture de la réponse, ce que le service a indiqué dans sa réponse, sans statut HTTP
failure-with-backend = { $what }, envoyée vers { $backend }
failure-with-model = { $what }, avec le modèle { $model }
failure-with-conceded = { $what }, les nouvelles tentatives ayant retiré { $fields }
failure-refused-next = Choisissez un autre modèle avec `/model`, ou lancez `bravebot doctor` pour voir le point d'accès et l'endroit où le journal de diagnostic est conservé
# Dit à la place de failure-refused-next quand la requête d'un tour précédent a aussi été refusée telle quelle avec un autre modèle, de sorte que la conversation conservée est peut-être en cause (BACKEND-37). Ne contient rien de ce que le service a écrit.
failure-refused-repeated-next = Un autre modèle a refusé la même conversation, elle est donc peut-être en cause. Lancez `/compact` pour la remplacer par un résumé ou démarrez une nouvelle session, et lancez `bravebot doctor` pour voir le point d'accès et l'endroit où le journal de diagnostic est conservé
# Dit pour le 404 d'une passerelle configurée à une requête de conversation, avec le statut après.
failure-gateway-no-endpoint = la passerelle n'a aucun point d'accès disponible pour ce modèle et ce compte
failure-gateway-no-endpoint-next = L'identifiant du modèle est peut-être erroné, ou les paramètres de confidentialité ou de politique de données de votre compte sur la passerelle l'excluent peut-être; choisissez un autre modèle avec `/model`, ou consultez les paramètres de compte de la passerelle pour voir ce que le compte autorise
failure-backend-aichat = le point d'accès Brave
failure-backend-bedrock = AWS Bedrock
failure-backend-gateway = une passerelle configurée
failure-backend-chatgpt = le compte ChatGPT
failure-backend-xai = le compte xAI
failure-conceded-cache-ttl = la durée du cache (promptCacheTtl)
failure-conceded-breakpoints = les repères du cache
failure-conceded-effort = le niveau d'effort (/effort)
failure-conceded-ceiling = la limite de réponse supposée (BRAVEBOT_OUTPUT_BUDGET)
failure-conceded-arguments = les arguments d'outil en flux
failure-conceded-thinking = la réflexion affichée
failure-transport = la requête n'est pas passée
failure-incomplete = la réponse s'est arrêtée avant la fin
failure-undecodable = la réponse n'a pas pu être lue
failure-unrecognised = le service a répondu par un échec que cette version ne reconnaît pas
failure-too-long = le modèle a atteint sa limite de sortie, que `BRAVEBOT_OUTPUT_BUDGET` relève ; la limite porte sur une seule réponse et non sur la fenêtre de contexte, donc la compaction ne la change pas
failure-too-long-at = le modèle a atteint sa limite de sortie de { $tokens } jetons, que `BRAVEBOT_OUTPUT_BUDGET` relève ; la limite porte sur une seule réponse et non sur la fenêtre de contexte, donc la compaction ne la change pas
failure-too-long-in-call = le modèle a atteint sa limite de sortie de { $tokens } jetons, que `BRAVEBOT_OUTPUT_BUDGET` relève, au milieu d'un appel à { $tool }, qui n'a donc pas été fait ; la limite porte sur une seule réponse et non sur la fenêtre de contexte, donc la compaction ne la change pas
failure-too-long-in-a-call = le modèle a atteint sa limite de sortie de { $tokens } jetons, que `BRAVEBOT_OUTPUT_BUDGET` relève, au milieu d'un appel d'outil, qui n'a donc pas été fait ; la limite porte sur une seule réponse et non sur la fenêtre de contexte, donc la compaction ne la change pas
failure-too-long-thinking = le modèle a atteint sa limite de sortie de { $tokens } jetons, que `BRAVEBOT_OUTPUT_BUDGET` relève, alors qu'il réfléchissait encore ; la limite porte sur une seule réponse et non sur la fenêtre de contexte, donc la compaction ne la change pas
failure-too-long-next = Demandez le travail en plus petites parties, ou relevez la limite dans le bloc env de ~/.bravebot/settings.json
failure-unconfigured = rien ici n'était configuré pour envoyer la requête
failure-blocked = un contrôle local a refusé de laisser sortir la requête
failure-workspace = l'espace de travail n'a pas pu être utilisé
failure-internal = un problème est survenu ici
failure-with-status = { $what } (HTTP { $status })
failure-with-attempts = { $what }, après { $attempts } tentatives
failure-with-next = { $what }. { $next }
failure-with-next-in-one = { $what } ; { $next }
failure-unauthorized-next = Lancez `bravebot auth status` pour voir la connexion ou la clé utilisée, et `bravebot doctor` pour voir le point d'accès
failure-billing-next = Ajoutez du crédit ou relevez la limite de dépenses sur la page de facturation ou de crédit du compte chez le fournisseur, et lancez `bravebot auth status` pour voir la clé utilisée
failure-premium-key-next = Lancez `bravebot auth login brave` pour remplacer la clé premium, ou `bravebot auth logout brave` pour envoyer les requêtes au point d'accès gratuit à la place. `bravebot auth status` montre la clé utilisée
failure-aws-sign-in-next = Lancez `{ $command }` pour vous reconnecter au compte AWS, et `bravebot auth status` pour voir la connexion utilisée
# Dit en dernier après une limite de débit. La première phrase est pour une requête vers une entrée
# `provider`, qui peut indiquer `maxRetries` dans ses options, la deuxième pour un compte AWS atteint
# par les variables de niveau, qui indique le nombre dans `BRAVEBOT_BEDROCK_MAX_RETRIES`, et la
# troisième pour tout service sans endroit où l'indiquer.
failure-rate-limited-entry-next = Augmentez `maxRetries` dans les options de cette entrée de fournisseur pour attendre plus longtemps, ou définissez `fallbackModel` dans ~/.bravebot/settings.json pour que le tour passe à un autre modèle
failure-rate-limited-variable-next = Augmentez `BRAVEBOT_BEDROCK_MAX_RETRIES` pour attendre plus longtemps, ou définissez `fallbackModel` dans ~/.bravebot/settings.json pour que le tour passe à un autre modèle
failure-rate-limited-next = Définissez `fallbackModel` dans ~/.bravebot/settings.json pour que le tour passe à un autre modèle, ou réessayez plus tard
failure-account-not-signed-in = pas connecté à un compte ChatGPT. Lancez `bravebot auth login chatgpt` pour vous connecter
failure-account-ended = la connexion ChatGPT a pris fin. Lancez `bravebot auth login chatgpt` pour vous reconnecter
failure-account-token-refused = OpenAI a refusé le jeton d'accès de la connexion ChatGPT. Lancez `bravebot auth login chatgpt` pour vous reconnecter
failure-account-unusable = la connexion ChatGPT enregistrée n'a pas pu être lue. Lancez `bravebot auth status chatgpt` pour voir pourquoi
failure-account-usage-limit = OpenAI indique que ce compte ChatGPT a atteint sa limite d'utilisation
failure-account-not-permitted = OpenAI n'autorise pas l'utilisation de ce compte ChatGPT de cette manière
failure-account-wait =
    { $minutes ->
        [one] { $what }, et le service a demandé une attente d'environ 1 minute
       *[other] { $what }, et le service a demandé une attente d'environ { $minutes } minutes
    }
failure-account-renewal-refused = la connexion ChatGPT n'a pas pu être renouvelée : la requête a été refusée
failure-account-renewal-rate-limited = la connexion ChatGPT n'a pas pu être renouvelée : le service limite le nombre de requêtes
failure-account-renewal-unavailable = la connexion ChatGPT n'a pas pu être renouvelée : la requête a rencontré un service indisponible
failure-account-renewal-incomplete = la connexion ChatGPT n'a pas pu être renouvelée : la réponse à la requête avait une forme illisible
failure-account-renewal-transport = la connexion ChatGPT n'a pas pu être renouvelée : la requête n'a pas abouti


## Ce que la fenêtre du bureau dit du compte ChatGPT

# Une phrase chacune, avec une majuscule initiale, qui dit ce qui s'est passé et quoi faire, pour la carte
# d'erreur de la fenêtre, sa carte d'exécution et le sélecteur de modèle. Elles sont choisies d'après
# l'étape qui a échoué et ne reprennent rien de ce que OpenAI, le fichier de connexion ou un fichier de
# réglages a dit. La fenêtre affiche { $command } comme du code : il est transmis et envoyé à côté de la
# phrase, et n'est pas écrit dans les mots entre apostrophes inversées. Les phrases du terminal pour les
# mêmes échecs sont en minuscules et reçoivent le statut d'un refus après elles, ce qu'une carte ne peut
# pas faire.
#
# La fenêtre et un éditeur lisent le catalogue de référence quelle que soit la langue de la machine
# (`bravebot-rpc` choisit en-US, `bravebot-host` et `bravebot-acp` n'en choisissent aucune), donc aucun
# programme ne lit le français de ces messages. Ils sont gardés pour que les deux catalogues contiennent les
# mêmes messages et que contrib/untranslated-messages.txt ne liste aucun manque.
desktop-chatgpt-not-signed-in = Vous n'êtes pas connecté à ChatGPT, donc lancez { $command } dans un terminal pour vous connecter.
desktop-chatgpt-ended = La connexion ChatGPT a pris fin, donc lancez { $command } dans un terminal pour vous reconnecter.
desktop-chatgpt-token-refused = OpenAI a refusé le jeton d'accès de la connexion ChatGPT, donc lancez { $command } dans un terminal pour vous reconnecter.
desktop-chatgpt-unusable = La connexion ChatGPT enregistrée n'a pas pu être lue, donc lancez { $command } dans un terminal pour en voir la raison.
desktop-chatgpt-renewal-refused = OpenAI a refusé de renouveler la connexion ChatGPT, donc réessayez plus tard.
desktop-chatgpt-renewal-rate-limited = La connexion ChatGPT n'a pas pu être renouvelée parce qu'OpenAI limite les requêtes, donc réessayez plus tard.
desktop-chatgpt-renewal-unavailable = La connexion ChatGPT n'a pas pu être renouvelée parce que le service de connexion d'OpenAI est indisponible, donc réessayez plus tard.
desktop-chatgpt-renewal-incomplete = La connexion ChatGPT n'a pas pu être renouvelée parce que la réponse d'OpenAI était incomplète, donc réessayez.
desktop-chatgpt-renewal-transport = La connexion ChatGPT n'a pas pu être renouvelée parce qu'OpenAI n'a pas pu être joint, donc vérifiez la connexion et réessayez.
desktop-chatgpt-usage-limit = OpenAI indique que ce compte ChatGPT a atteint sa limite d'utilisation, donc réessayez plus tard.
# Dit quand le refus est arrivé en 429 avec une attente demandée, pour l'un ou l'autre refus, comme le dit le
# terminal. La requête n'est pas renvoyée, donc toute l'attente reste à venir.
desktop-chatgpt-usage-limit-wait =
    { $minutes ->
        [one] OpenAI indique que ce compte ChatGPT a atteint sa limite d'utilisation, donc réessayez dans environ 1 minute.
       *[other] OpenAI indique que ce compte ChatGPT a atteint sa limite d'utilisation, donc réessayez dans environ { $minutes } minutes.
    }
desktop-chatgpt-not-permitted = OpenAI n'autorise pas ce compte ChatGPT à être utilisé de cette façon, donc utilisez un autre compte ou un modèle d'un autre service.
desktop-chatgpt-not-permitted-wait =
    { $minutes ->
        [one] OpenAI n'autorise pas ce compte ChatGPT à être utilisé de cette façon et a demandé une attente d'environ 1 minute, donc utilisez un autre compte ou un modèle d'un autre service.
       *[other] OpenAI n'autorise pas ce compte ChatGPT à être utilisé de cette façon et a demandé une attente d'environ { $minutes } minutes, donc utilisez un autre compte ou un modèle d'un autre service.
    }
# Ce que la fenêtre raconte quand un tour continue ou change de modèle après un échec du compte en chemin :
# un résumé qu'il n'a pas pu faire, et le modèle qu'il quitte pour le fallbackModel de la personne. Le premier
# est suivi de la phrase du compte ci-dessus, donc chaque ligne est une seule phrase.
desktop-compaction-failed = La conversation n'a pas pu être résumée, donc le tour continue avec les messages qu'il a.
desktop-chatgpt-fell-back-rate-limited = Ce tour passe de { $from } à { $to } parce que la connexion ChatGPT n'a pas pu être renouvelée pendant qu'OpenAI limite les requêtes.
desktop-chatgpt-fell-back-unavailable = Ce tour passe de { $from } à { $to } parce que la connexion ChatGPT n'a pas pu être renouvelée pendant que le service de connexion d'OpenAI est indisponible.
desktop-chatgpt-fell-back = Ce tour passe de { $from } à { $to } parce que le compte ChatGPT n'a pas pu être utilisé.
# Les avertissements du sélecteur de modèle, un pour chaque façon dont les modèles du compte n'ont pas pu
# être listés. Le premier concerne un fichier de connexion illisible quand une entrée des réglages nomme les
# modèles, ce qui n'offre aucune ligne. Le deuxième concerne une liste qui n'a pas pu être lue, où le
# sélecteur montre la liste intégrée. Les deux derniers concernent une liste refusée par un code qui désigne
# le compte, où se reconnecter ne change rien.
desktop-chatgpt-models-unreadable = Impossible de charger les modèles de ChatGPT, donc réessayez, ou lancez { $command } dans un terminal pour vous reconnecter.
desktop-chatgpt-models-compiled = Impossible de charger les modèles de ChatGPT, donc la liste affichée est intégrée et peut nommer un modèle que le compte ne peut pas utiliser ; réessayez, ou lancez { $command } dans un terminal pour vous reconnecter.
desktop-chatgpt-models-usage-limit = Impossible de charger les modèles de ChatGPT parce que le compte a atteint sa limite d'utilisation, donc réessayez plus tard.
desktop-chatgpt-models-not-permitted = Impossible de charger les modèles de ChatGPT parce qu'OpenAI n'autorise pas ce compte à être utilisé de cette façon, donc utilisez un autre compte ou un modèle d'un autre service.
desktop-xai-models-unreadable = Impossible de charger les modèles de xAI, donc réessayez, ou lancez { $command } dans un terminal pour vous reconnecter.
desktop-chatgpt-models-empty = Le compte ChatGPT ne propose aucun modèle que cette machine autorise, donc aucun de ses modèles ne peut être choisi.
desktop-xai-models-empty = Le compte xAI ne propose aucun modèle que cette machine autorise, donc aucun de ses modèles ne peut être choisi.

## Ce que la fenêtre dit du compte xAI

# Une phrase chacun, avec une majuscule de phrase, qui dit ce qui s'est passé et quoi faire, pour la
# carte d'erreur de la fenêtre et sa carte d'exécution. Elles sont choisies d'après l'étape qui a échoué et ne
# répètent rien de ce que xAI, le fichier de connexion ou un fichier de réglages a dit. La fenêtre dessine
# { $command } comme du code, donc il est passé et envoyé à côté de la phrase. La fenêtre lit le catalogue de
# référence quelle que soit la langue de la machine, donc aucun programme ne lit le français de ces messages.
desktop-xai-not-signed-in = Vous n'êtes pas connecté à xAI, donc lancez { $command } dans un terminal pour vous connecter.
desktop-xai-ended = La connexion xAI a pris fin, donc lancez { $command } dans un terminal pour vous reconnecter.
desktop-xai-token-refused = Le jeton d'accès de la connexion xAI a été refusé, et un nouveau aussi, donc lancez { $command } dans un terminal pour vous reconnecter.
desktop-xai-not-permitted = La requête a été refusée par xAI pour ce compte, et se reconnecter n'y changera rien, donc vérifiez l'offre chez xAI ou choisissez un autre modèle.
desktop-xai-unusable = La connexion xAI enregistrée n'a pas pu être lue, donc lancez { $command } dans un terminal pour savoir pourquoi.
desktop-xai-renewal-refused = La connexion xAI n'a pas pu être renouvelée parce que xAI a refusé la requête, donc réessayez plus tard.
desktop-xai-renewal-rate-limited = La connexion xAI n'a pas pu être renouvelée parce que xAI limite les requêtes, donc réessayez plus tard.
desktop-xai-renewal-unavailable = La connexion xAI n'a pas pu être renouvelée parce que xAI est indisponible, donc réessayez plus tard.
desktop-xai-renewal-incomplete = La connexion xAI n'a pas pu être renouvelée parce que la réponse de xAI n'a pas pu être lue, donc réessayez.
desktop-xai-renewal-transport = La connexion xAI n'a pas pu être renouvelée parce que xAI n'a pas pu être joint, donc vérifiez la connexion et réessayez.
desktop-xai-fell-back-rate-limited = Ce tour passe de { $from } à { $to } parce que la connexion xAI n'a pas pu être renouvelée pendant que xAI limite les requêtes.
desktop-xai-fell-back-unavailable = Ce tour passe de { $from } à { $to } parce que la connexion xAI n'a pas pu être renouvelée pendant que xAI est indisponible.
desktop-xai-fell-back = Ce tour passe de { $from } à { $to } parce que le compte xAI n'a pas pu être utilisé.
desktop-accounts-name-brave = Service premium de Brave
desktop-accounts-name-bedrock = Amazon Bedrock
desktop-accounts-name-bedrock-profile = Amazon Bedrock ({ $profile })
desktop-accounts-name-gateways = Passerelles
desktop-accounts-name-chatgpt = Compte ChatGPT
desktop-accounts-name-xai = Compte xAI
desktop-accounts-misconfigured = Les réglages n'ont pas pu être lus, donc ceci n'a pas pu être vérifié.
desktop-accounts-nowhere = Cet ordinateur n'a pas de répertoire d'état bravebot où garder une connexion.
desktop-accounts-brave-unreadable = La clé premium enregistrée n'a pas pu être lue, donc déconnectez-vous, puis saisissez-la à nouveau.
desktop-accounts-chatgpt-unreadable = La connexion ChatGPT enregistrée n'a pas pu être lue, donc reconnectez-vous ou déconnectez-vous.
desktop-accounts-xai-unreadable = La connexion xAI enregistrée n'a pas pu être lue, donc reconnectez-vous ou déconnectez-vous.
desktop-accounts-bedrock-lapsed = La session AWS a pris fin, donc reconnectez-vous.
desktop-accounts-bedrock-no-profile = L'AWS CLI n'a pas de profil de ce nom.
desktop-accounts-bedrock-no-cli = L'AWS CLI n'est pas installée.
desktop-accounts-bedrock-undecodable = La réponse de l'AWS CLI n'a pas pu être lue.
desktop-accounts-bedrock-timed-out = L'AWS CLI n'a pas répondu à temps, donc actualisez pour redemander.
desktop-accounts-gateway-none-configured = Les réglages gérés de cet ordinateur n'autorisent aucune passerelle.
desktop-accounts-gateway-unrecorded = Une clé est enregistrée pour ce service, mais aucun réglage ne le nomme, donc aucune session ne l'envoie.
desktop-accounts-gateway-absent = Aucune clé n'est définie pour cette passerelle.
desktop-accounts-keys-unreadable = Le fichier des clés de passerelle n'a pas pu être lu, donc il a été laissé tel quel.
desktop-accounts-not-checked = Non vérifié.
desktop-accounts-not-removed = La connexion n'a pas pu être retirée de cet ordinateur.
desktop-accounts-sign-in-nowhere = Rien ne peut être enregistré sur cet ordinateur, donc la connexion n'a pas commencé.
desktop-accounts-sign-in-misconfigured = Les réglages n'ont pas pu être lus, donc la connexion n'a pas commencé.
plugin-manage-not-writable = Les plugins ne peuvent pas être modifiés tant que rien n'est enregistré
desktop-plugin-add-not-absolute = Rien n'a été installé depuis { $path } : choisissez le dossier du plugin, ou saisissez son chemin complet
desktop-plugin-job-running = Un plugin est déjà en cours d'ajout ou de mise à jour
desktop-accounts-sign-in-chatgpt-is-a-gateway = Une passerelle des réglages s'appelle chatgpt, donc le compte ChatGPT ne peut pas aussi être connecté.
desktop-accounts-sign-in-xai-is-a-gateway = Une passerelle des réglages s'appelle xai, donc le compte xAI ne peut pas aussi être connecté.
desktop-accounts-sign-in-stored = Une connexion est déjà enregistrée, donc elle a été laissée telle quelle.
desktop-accounts-openai-refused = OpenAI a refusé la connexion, donc rien n'a été enregistré.
desktop-accounts-openai-rate-limited = OpenAI limite les requêtes, donc rien n'a été enregistré. Réessayez plus tard.
desktop-accounts-openai-unavailable = Le service de connexion d'OpenAI est indisponible, donc rien n'a été enregistré. Réessayez plus tard.
desktop-accounts-openai-incomplete = La réponse d'OpenAI était incomplète, donc rien n'a été enregistré.
desktop-accounts-openai-transport = OpenAI n'a pas pu être joint, donc rien n'a été enregistré. Vérifiez la connexion et réessayez.
desktop-accounts-chatgpt-listener = Le navigateur n'a pas pu être attendu sur cet ordinateur, donc la connexion n'a pas commencé.
desktop-accounts-chatgpt-timed-out = Le navigateur n'est pas revenu à temps, donc rien n'a été enregistré.
desktop-accounts-chatgpt-not-completed = Le navigateur n'a pas terminé la connexion, donc rien n'a été enregistré. Réessayez.
desktop-accounts-chatgpt-client-changed = Le navigateur a renvoyé un autre client que celui enregistré, donc rien n'a changé. Déconnectez-vous, puis reconnectez-vous.
desktop-accounts-chatgpt-no-use-scope = La connexion n'a pas autorisé bravebot à utiliser l'abonnement, donc rien n'a été enregistré. Reconnectez-vous et autorisez-le.
desktop-accounts-xai-refused = xAI a refusé la connexion, donc rien n'a été enregistré.
desktop-accounts-xai-rate-limited = xAI limite les requêtes, donc rien n'a été enregistré. Réessayez plus tard.
desktop-accounts-xai-unavailable = xAI est indisponible, donc rien n'a été enregistré. Réessayez plus tard.
desktop-accounts-xai-incomplete = La réponse de xAI n'a pas pu être lue, donc rien n'a été enregistré.
desktop-accounts-xai-transport = xAI n'a pas pu être joint, donc rien n'a été enregistré. Vérifiez la connexion et réessayez.
desktop-accounts-xai-denied = xAI a refusé la connexion, donc rien n'a été enregistré.
desktop-accounts-xai-expired = Le code n'a pas été utilisé à temps, donc rien n'a été enregistré.
desktop-accounts-clock = L'horloge de cet ordinateur est réglée avant 1970, donc rien n'a été enregistré. Réglez l'horloge et réessayez.
desktop-accounts-not-stored = La connexion n'a pas pu être enregistrée sur cet ordinateur.
desktop-accounts-cancelled = Connexion annulée.
desktop-accounts-key-incognito = Une session incognito ne garde rien sur le disque, donc aucune clé ne peut être enregistrée.
desktop-accounts-key-nowhere = Cet ordinateur n'a pas de répertoire d'état bravebot où garder une clé.
desktop-accounts-key-brave-unreadable = La clé premium enregistrée n'a pas pu être lue, donc elle a été laissée telle quelle. Déconnectez-vous pour la retirer, puis saisissez à nouveau la clé.
desktop-accounts-key-misconfigured = Les réglages n'ont pas pu être lus, donc aucune clé ne peut être enregistrée.
desktop-accounts-key-not-offered = Ces réglages ne proposent aucune passerelle de ce nom pour laquelle enregistrer une clé.
desktop-accounts-key-cannot-record = Une clé pour ce service n'est envoyée qu'une fois que vos réglages le nomment, et ils ne peuvent pas être modifiés pour le nommer, donc aucune clé n'a été demandée.
desktop-accounts-key-needs-project = Une clé pour Google Vertex AI est enregistrée avec le projet et l'emplacement avec lesquels elle sert, que cette fenêtre ne demande pas. Exécutez bravebot auth login gateway google-vertex dans un terminal ; aucune clé n'a donc été demandée.
desktop-accounts-key-empty = Aucune clé n'a été saisie, donc rien n'a été enregistré.
desktop-accounts-key-stored-already = Une clé est déjà enregistrée, donc elle a été laissée telle quelle.
desktop-accounts-key-not-stored = La clé n'a pas pu être enregistrée sur cet ordinateur.
desktop-accounts-key-not-recorded = La clé est enregistrée, mais vos réglages n'ont pas pu être modifiés pour nommer ce service, donc aucune session ne l'envoie tant qu'ils ne le font pas.

desktop-accounts-sign-in-bedrock-pinned-off = Les réglages gérés de cet ordinateur désactivent Bedrock pour tous les utilisateurs, et aucun bloc de fournisseur amazon-bedrock ne nomme de compte AWS, donc il n'y a rien à quoi se connecter.
desktop-accounts-sign-in-bedrock-off = { $switch } a une autre valeur que 1, ce qui désactive Bedrock, et aucun bloc de fournisseur amazon-bedrock ne nomme de compte AWS, donc il n'y a rien à quoi se connecter.
desktop-accounts-sign-in-no-aws-account = Aucun compte AWS n'est configuré pour Bedrock, donc il n'y a rien à quoi se connecter. Définissez { $region } et un modèle dans l'une de { $tiers }.
desktop-accounts-sign-in-aws-gone = Les réglages ne nomment plus ce compte AWS, donc la connexion n'a pas commencé.
desktop-accounts-aws-no-cli = L'AWS CLI n'est pas installée, donc la connexion n'a pas commencé.
desktop-accounts-aws-no-profile = L'AWS CLI n'a pas de profil de ce nom, donc la connexion n'a pas commencé.
desktop-accounts-aws-not-completed = La connexion à AWS n'a pas abouti.
desktop-accounts-aws-undecodable = La réponse de l'AWS CLI n'a pas pu être lue, donc la session n'a pas pu être vérifiée.
desktop-accounts-aws-still-signed-out = L'AWS CLI a terminé la connexion, et le profil ne donne toujours aucun identifiant pour signer une requête.
desktop-accounts-bedrock-recorded = Vos réglages définissent maintenant { $switch }=1, donc une session utilise Bedrock sans qu'il soit exporté.
desktop-accounts-bedrock-not-recorded = { $switch }=1 n'a pas pu être écrit dans vos réglages, donc il doit encore être exporté pour qu'une session utilise Bedrock.
desktop-accounts-bedrock-not-recorded-incognito = Une session incognito n'enregistre rien, donc { $switch }=1 doit encore être exporté pour qu'une session utilise Bedrock.
desktop-accounts-bedrock-overruled = Un fichier de réglages donne à { $switch } une autre valeur que 1, donc une session utilise Bedrock seulement là où { $switch }=1 est exporté.
desktop-accounts-bedrock-left = Vos réglages nomment déjà { $switch }, donc ils ont été laissés tels quels, et une session utilise Bedrock seulement là où { $switch }=1 est exporté ou là où les réglages d'un projet le définissent.


## Répéter une consigne

loop-needs-a-prompt =
    /loop demande quelque chose à répéter, comme /loop 5m vérifie le déploiement, ou
    /loop surveille la compilation pour laisser chaque tour dire quand recommencer
loop-started-every =
    boucle { $number } : répétition toutes les { $every } ; /loop stop { $number } l'arrête, comme ctrl-c ou partir
loop-started-self-paced =
    boucle { $number } : répétition au rythme que fixe chaque tour ; /loop stop { $number } l'arrête, comme ctrl-c ou partir
# La réponse à la commande nue. La consigne en fait partie parce que la note ci-dessus a défilé,
# et qui demande ce qui se répète a le plus souvent perdu de vue ce qu'il avait lancé.
loop-active = boucle { $number }, répétition : { $prompt } · { $pace } · { $when }
loop-ends-with = /loop stop <numéro> en arrête une, /loop stop seul arrête la seule, et ctrl-c ou partir les arrêtent toutes
loop-none =
    rien ne se répète. /loop 5m vérifie le déploiement envoie une ligne toutes les cinq minutes,
    /loop surveille la compilation laisse chaque tour dire quand recommencer, et /loop stop arrête
    l'une comme l'autre
# La partie de la ligne sous la zone de saisie qui dit qu'une boucle tourne, la seule chose à
# l'écran qui le dise entre deux passages. Courte exprès : elle partage cette ligne avec le mode et
# les mesures, et une partie qui ne tient pas dans le terminal est une partie que la ligne laisse.
loop-hint = en boucle
loop-hint-next = en boucle, prochaine dans { $next }
loop-hint-several = { $count } boucles
loop-hint-several-next = { $count } boucles, prochaine dans { $next }
loop-interval-raised = l'intervalle a été relevé à { $every }, le plus rapide qu'une boucle aille
loop-interval-capped = l'intervalle a été plafonné à { $every }, le plus long qu'une boucle vive
loop-full = { $count } boucles se répètent déjà, ce qu'une session peut en tenir ; /loop stop <numéro> en arrête une
loop-stop-which = { $count } boucles se répètent, /loop stop demande donc le numéro de celle à arrêter ; /loop les liste
loop-no-such = aucune boucle n'a le numéro { $number } ; /loop liste ce qui se répète
loop-stopped-numbered = la boucle { $number } est arrêtée
loop-stopped-all = les { $count } boucles sont arrêtées
loop-cleared-all = les { $count } boucles sont arrêtées, car elles appartenaient à la session effacée
loop-tick = boucle { $number }, passage { $count }
loop-tick-quiet = { $quiet ->
    [one] boucle { $number }, passage { $count }, après { $quiet } passage sans rien trouver
   *[other] boucle { $number }, passage { $count }, après { $quiet } passages sans rien trouver
    }
loop-stopped = la boucle est arrêtée
loop-cleared = la boucle est arrêtée, car elle appartenait à la session effacée
loop-aged-out = la boucle { $number } a tourné une semaine et s'est arrêtée d'elle-même
loop-unpaced = ce tour n'a pas dit quand recommencer, la boucle { $number } est donc arrêtée
loop-finished = ce tour a dit que la boucle est terminée, la boucle { $number } est donc arrêtée
loop-busy = /loop commence par un tour à lui, il attend donc la fin de celui-ci
loop-replaces-goal =
    l'objectif qui était fixé a été retiré : une session ne travaille qu'à une chose à la fois
loop-armed-by-the-turn =
    boucle { $number } : nouveau regard dans { $after }, en répétant ce que vous avez demandé ;
    /loop stop { $number } l'arrête, comme ctrl-c ou partir
loop-not-armed-under-a-goal =
    un regard plus tard a été demandé sans être lancé : cette session travaille vers un objectif,
    et elle fait une chose à la fois
loop-not-armed-under-a-watch =
    un regard plus tard a été demandé sans être lancé : cette session surveille déjà un fichier,
    et elle fait une chose à la fois
after-needs-a-delay =
    /after demande un délai et quelque chose à envoyer, comme dans /after 5m vérifie le déploiement
after-started =
    envoi unique dans { $delay }, boucle { $number } ; /loop stop { $number } l'annule, comme ctrl-c ou partir
after-active = boucle { $number }, envoi différé : { $prompt } · { $when }
after-sent = envoi de ce que /after retenait
after-hint = envoi différé
after-hint-next = envoi dans { $next }
after-delay-raised = le délai a été relevé à { $delay }, ce qui est le plus court que /after accepte
after-delay-capped = le délai a été plafonné à { $delay }, ce qui est le plus long que /after attend


## Travailler jusqu'à ce qu'une condition soit remplie

goal-set =
    objectif : { $condition }. Rien ne démarre tant que vous n'avez pas envoyé quelque chose ;
    ensuite chaque tour est jugé par rapport à lui. Ctrl-c le retire, et partir aussi
goal-replaced = l'objectif qui était fixé a été remplacé
goal-cleared = l'objectif est retiré
goal-paused =
    l'objectif est suspendu : les tours ne sont pas jugés par rapport à lui avant /goal resume, et
    /goal clear le retire toujours
goal-already-paused = l'objectif est déjà suspendu ; /goal resume le réarme
goal-resumed = l'objectif est repris : le prochain tour est de nouveau jugé par rapport à lui
goal-not-paused = l'objectif n'est pas suspendu
goal-none =
    aucun objectif n'est fixé. /goal <condition> en fixe un, comme /goal cargo test se termine
    avec le code 0, et /goal clear le retire
goal-active = objectif : { $condition }
goal-last-check = la dernière vérification a dit : { $reason }
goal-usage = il est en cours depuis { $elapsed } et la session a dépensé { $tokens } depuis qu'il est fixé
goal-never-checked = rien n'a encore été jugé par rapport à lui
goal-not-met = l'objectif n'est pas encore atteint : { $reason }
goal-not-met-unsaid =
    l'objectif n'est pas encore atteint, et la vérification n'a pas dit ce qui manque
goal-met = l'objectif est atteint : { $reason }
goal-met-unsaid = l'objectif est atteint
goal-impossible = l'objectif ne peut pas être atteint, il est donc retiré : { $reason }
goal-unreadable =
    la vérification n'a pas répondu par un verdict : il n'y a donc rien sur quoi agir et
    l'objectif est retiré
goal-quarantined =
    cette conversation a rencontré du contenu non fiable ; un verdict à son sujet n'est donc pas
    quelque chose sur quoi ce programme a le droit d'agir, et l'objectif est retiré
goal-spent =
    l'objectif a renvoyé le travail { $rounds } fois sans être atteint, et s'est arrêté plutôt que
    de continuer
goal-stalled =
    l'objectif a renvoyé le travail sans qu'un tour appelle un outil, et a cessé de le renvoyer ;
    il reste défini, et votre prochain message sera jugé par rapport à lui
goal-failed = l'objectif n'a pas pu être vérifié ({ $problem }), il est donc retiré
goal-ended-unexpectedly = la vérification de l'objectif s'est terminée de façon inattendue
goal-replaces-loop =
    la boucle qui tournait a été arrêtée : une session ne travaille qu'à une chose à la fois


## Ce que la fenêtre de bureau dit de /goal

desktop-goal-set =
    Objectif : { $condition }. Rien ne démarre tant que vous n'avez pas envoyé quelque chose.
    Ensuite chaque tour est jugé par rapport à lui, et /goal clear le retire.
desktop-goal-replaced = L'objectif qui était fixé a été remplacé.
desktop-goal-replaces-watches =
    Les surveillances en cours ont été arrêtées, car une discussion ne travaille qu'à une chose à
    la fois.
desktop-goal-replaces-loops =
    Toutes les boucles en cours ont été arrêtées, car une discussion ne travaille qu'à une chose à
    la fois.
desktop-loop-replaces-goal =
    L'objectif qui était fixé a été retiré, car une discussion ne travaille qu'à une chose à la
    fois.
desktop-goal-cleared = L'objectif est retiré.
desktop-goal-paused =
    L'objectif est suspendu. Les tours ne sont pas jugés par rapport à lui avant /goal resume, et
    /goal clear le retire toujours.
desktop-goal-already-paused = L'objectif est déjà suspendu. /goal resume le réarme.
desktop-goal-resumed = L'objectif est repris. Le prochain tour est de nouveau jugé par rapport à lui.
desktop-goal-not-paused = L'objectif n'est pas suspendu.
desktop-goal-none =
    Aucun objectif n'est fixé. /goal <condition> en fixe un, comme /goal cargo test se termine
    avec le code 0, et /goal clear le retire.
desktop-goal-active = Objectif : { $condition }
desktop-goal-last-check = La dernière vérification a dit : { $reason }
desktop-goal-usage =
    Il a duré { $elapsed } et la discussion a dépensé { $tokens } depuis qu'il a été fixé.
desktop-goal-never-checked = Rien n'a encore été jugé par rapport à lui.
desktop-goal-not-met = L'objectif n'est pas encore atteint : { $reason }
desktop-goal-not-met-unsaid =
    L'objectif n'est pas encore atteint, et la vérification n'a pas dit ce qui manque.
desktop-goal-met = L'objectif est atteint : { $reason }
desktop-goal-met-unsaid = L'objectif est atteint.
desktop-goal-impossible = L'objectif ne peut pas être atteint, il est donc retiré : { $reason }
desktop-goal-unreadable =
    La vérification n'a pas répondu par un verdict : il n'y a donc rien sur quoi agir et
    l'objectif est retiré.
desktop-goal-quarantined =
    Cette discussion a rencontré du contenu non fiable. Un verdict à son sujet n'est donc pas
    quelque chose sur quoi ce programme a le droit d'agir, et l'objectif est retiré.
desktop-goal-spent =
    L'objectif a renvoyé le travail { $rounds } fois sans être atteint, et s'est arrêté plutôt que
    de continuer.
desktop-goal-stalled =
    L'objectif a renvoyé le travail sans qu'un tour appelle un outil, et a cessé de le renvoyer.
    Il reste défini, et votre prochain message sera jugé par rapport à lui.
desktop-goal-failed = L'objectif n'a pas pu être vérifié ({ $problem }), il est donc retiré.
desktop-goal-ended-unexpectedly = La vérification de l'objectif s'est terminée de façon inattendue.


## Ce que la fenêtre dit de l'agent d'une conversation (ADDRESS-3, ADDRESS-13)

desktop-agent-standing =
    Chaque tour utilise { $agent }. Tapez @ et un nom pour utiliser un autre agent pendant un tour.
desktop-agent-by-setting =
    Chaque tour utilise { $agent }, choisi par le réglage agent. Tapez @ et un nom pour utiliser un autre agent pendant un tour, ou choisissez-en un dans la zone de message avant le premier tour d'une nouvelle conversation.
desktop-agent-gone = L'agent { $agent } n'existe plus, donc cette conversation se poursuit sans agent.
desktop-agent-setting-gone =
    L'agent { $agent }, désigné par le réglage agent, n'existe pas, donc cette conversation se poursuit sans agent.
desktop-agent-missing = L'agent { $agent } n'existe plus. Choisissez un autre agent.
desktop-agent-model-not-allowed =
    { $agent } utilise { $model }, que les réglages gérés de cet ordinateur n'autorisent pas. Choisissez un autre agent.
desktop-agent-model-retrieves =
    { $agent } utilise { $model }, qui cherche sur le web avant de répondre et n'est donc pas demandé. Choisissez un autre agent.
desktop-agent-model-unconfigured =
    { $agent } utilise { $model }, et aucun fournisseur nommé { $id } n'est configuré. Choisissez un autre agent ou ajoutez le fournisseur dans les réglages.
desktop-agent-model-needs-sign-in =
    { $agent } utilise { $model }, qui exige une connexion. Choisissez un autre agent ou connectez-vous depuis les réglages.


## Être averti quand un fichier change

watch-armed =
    la veille { $number } porte sur { $path } : vous serez averti dès qu'il sera écrit, supprimé
    ou créé, sans qu'un tour tourne. /watch les liste, /watch stop { $number } arrête celle-ci, et
    ctrl-c les arrête toutes
watch-not-armed-under-a-loop =
    une veille sur un fichier a été demandée sans être posée : une boucle tourne, et une session
    ne fait qu'une seule chose à la fois qui se produise sans que personne ne tape
watch-not-armed-under-a-goal =
    une veille sur un fichier a été demandée sans être posée : cette session travaille vers un
    objectif, et elle fait une chose à la fois
watch-not-armed-full =
    une veille sur un fichier a été demandée sans être posée : { $count } sont déjà actives, le
    maximum qu'une session garde. /watch stop <n> en arrête une
watch-not-armed-unreadable =
    une veille sur { $path } a été demandée sans être posée : ce chemin ne peut pas être regardé d'ici
watch-refused-under-a-loop =
    aucune veille n'est posée : une boucle tourne, et une session ne fait qu'une seule chose à la
    fois qui se produise sans que personne ne tape. /loop stop arrête la boucle
watch-refused-under-a-goal =
    aucune veille n'est posée : cette session travaille vers un objectif, et elle fait une chose à
    la fois. /goal clear abandonne l'objectif
watch-refused-unreadable =
    aucune veille n'est posée sur { $path } : cette session n'atteint pas ce chemin
watch-already = la veille { $number } porte déjà sur { $path }
watch-refused-directory =
    aucune veille n'est posée sur { $path } : c'est un dossier, et une veille porte sur un fichier
watch-fired =veille { $number } : { $path } semble avoir été écrit
watch-fired-removed = veille { $number } : { $path } n'existe plus
watch-fired-appeared = veille { $number } : { $path } existe maintenant
watch-listed =
    veille { $number } : { $path }, posée au tour { $turn }, il reste { $left }
watch-listed-by-you =
    veille { $number } : { $path }, posée par vous, il reste { $left }
watch-none =
    rien n'est sous veille. /watch <chemin> en pose une sur un fichier, comme le fait un tour
    quand vous demandez à être averti à son sujet, et /watch stop <n> en arrête une
watch-no-such = il n'y a pas de veille { $number }. /watch liste celles qui sont actives
watch-command-takes =
    /watch liste ce que cette session surveille, /watch <chemin> pose une veille sur ce fichier,
    et /watch stop <n> arrête celle qui porte ce numéro
watch-stopped = la veille { $number } est arrêtée
watch-stopped-with-its-turn =
    la veille { $number } est arrêtée : arrêter le tour qu'elle a lancé est la façon de dire que
    vous en avez fini avec elle
watch-aged-out = la veille { $number } dure depuis une semaine et s'est arrêtée d'elle-même
watch-out-of-reach =
    la veille { $number } est arrêtée : cette session n'atteint plus le chemin qu'elle surveillait
watches-stopped = { $count ->
    [one] { $count } veille est arrêtée
   *[other] { $count } veilles sont arrêtées
    }
watches-replaced = { $count ->
    [one] { $count } veille active a pris fin : une session n'en fait qu'une à la fois
   *[other] { $count } veilles actives ont pris fin : une session n'en fait qu'une à la fois
    }
watches-cleared = { $count ->
    [one] { $count } veille active a pris fin avec la conversation où elle a été posée
   *[other] { $count } veilles actives ont pris fin avec la conversation où elles ont été posées
    }

## Les copies de travail gardées par un délégué

checkouts-listed = { $id } : faite pour le délégué { $delegate } du commit { $commit }, dans { $path }
# La taille est un nombre de kilo-octets, de méga-octets ou de giga-octets.
checkouts-size = { $id } : elle a pris { $size } sur le disque à la fin de son délégué
checkouts-size-partial =
    { $id } : elle a pris au moins { $size } sur le disque à la fin de son délégué, car tout n'a pas pu être mesuré
checkouts-size-unmeasured = { $id } : sa taille est mesurée à la fin de son délégué
# La branche distante est nommée comme git la nomme, par exemple origin/main.
checkouts-pushed =
    { $id } : sur la branche { $branch }, et { $remote } est au même commit, donc ce commit est poussé
checkouts-detached-pushed =
    { $id } : sur aucune branche, et { $remote } est au même commit, donc ce commit est poussé
checkouts-unpushed = { $id } : sur la branche { $branch }, à un commit où aucune branche distante ne se trouve
checkouts-detached-unpushed = { $id } : sur aucune branche, à un commit où aucune branche distante ne se trouve
checkouts-head-unread =
    { $id } : le commit où elle se trouve n'a pas pu être lu, donc on ne sait pas si ce commit est poussé
checkouts-nothing-done = { $id } : rien n'y a été fait, d'après ce qui est enregistré
checkouts-written = { $id } : fichiers écrits : { $paths }
checkouts-more = { $count } de plus
checkouts-referenced = { $count ->
    [one] { $id } : { $count } écriture par une référence, dont le chemin n'a pas été enregistré
   *[other] { $id } : { $count } écritures par une référence, dont les chemins n'ont pas été enregistrés
    }
checkouts-unread =
    { $id } : son état n'a pas été lu, donc un fichier modifié autrement que par une écriture
    n'est pas nommé ici
checkouts-none =
    cette session ne garde aucune copie de travail. Un délégué qui en reçoit une la garde quand
    quelque chose y a été fait
checkouts-unlisted =
    la copie de travail { $id } dans { $path } : aucun enregistrement de session ne la liste, et une autre session peut l'utiliser. Si aucune ne le fait, supprimez le répertoire et lancez git worktree prune pour la retirer
checkouts-no-such =
    cette session ne garde pas de copie de travail { $id }. /checkouts liste celles qu'elle garde
checkouts-command-takes =
    /checkouts liste les copies de travail que cette session garde, /checkouts apply <n> [chemin ...]
    rapporte les fichiers écrits dans celle qui porte ce numéro, ou seulement les chemins nommés, et
    /checkouts remove <n> la supprime
# Suivi d'une ligne par fichier, telle que la porte d'écriture l'a formulée.
checkouts-applied = des fichiers de la copie de travail { $id } ont été rapportés :
checkouts-not-applied = rien de la copie de travail { $id } n'a été rapporté :
checkouts-removed = la copie de travail { $id } dans { $path } est supprimée
checkouts-not-removed =
    la copie de travail { $id } dans { $path } n'a pas pu être supprimée, et reste gardée
checkouts-worked-from =
    la copie de travail { $id } dans { $path } est gardée, car le répertoire de travail ou un répertoire ajouté avec /add-dir s'y trouve
checkouts-kept = la copie de travail { $id } est gardée
memory-none = aucune définition chargée ici ne garde de mémoire
memory-left-in-home = Définitions qui ne gardent aucune mémoire parce que le répertoire de travail de cette session est votre répertoire personnel, ou est ~/.bravebot ou se trouve dedans : { $names }. Lancez bravebot dans un répertoire de projet pour leur en donner une
memory-withheld = { $name } : { $path }, retenue, car la carte ne fait pas confiance à ce chemin
memory-withheld-recorded =
    { $name } : { $path }, retenue, car une écriture a laissé ce chemin non fiable et le registre en garde encore le chemin
memory-not-read = { $name } : { $path }, non lue, car c'est un lien, on y accède par un lien ou ce n'est pas un fichier
memory-empty = { $name } : { $path }, rien n'y est gardé pour l'instant
memory-kept = { $name } : { $path }, un fichier y est gardé

remove-checkout-title = supprimer cette copie de travail ?
remove-checkout-which = la copie de travail { $id }, faite pour le délégué { $delegate }, se trouve dans
remove-checkout-explained =
    Quelque chose y a été fait, et rien ne ramène ce travail ici. La supprimer efface le
    répertoire et tout ce qu'il contient.
remove-checkout-yes = la supprimer
remove-checkout-no = la garder


## Où va une ligne envoyée pendant que quelque chose tourne, à côté de sa marque

queued-into-this-turn = au prochain cycle du tour
queued-its-own-turn = un nouveau tour ensuite
queued-into-the-next-turn = dans le tour suivant
queued-carried-out = exécutée après ceci
queued-run = lancée dans votre shell
queued-carried-out-after = après { $line }
queued-a-prompt = l'invite précédente
queued-a-shell-line = la ligne de shell précédente
queued-remove = retirer
queued-clear-all = tout retirer
queued-more = { $count ->
    [one] et 1 autre en attente
   *[other] et { $count } autres en attente
    }


## Coller, déposer et joindre

paste-arrived-empty =
    ce collage est arrivé vide : le terminal ne transmet que du texte, une image demande
    donc { $chord }
paste-not-a-command = une image n'est pas une commande : quittez le mode shell pour en coller une
paste-not-with-a-command =
    une image ne part pas avec cette commande : envoyez-la dans une invite pour qu'elle soit vue
paste-with-the-first-tick =
    cette image part avec le premier passage de cette boucle ; les suivants disent qu'elle a été
    collée
paste-too-large = cette image fait { $size }, et un collage en porte au plus { $limit }
attachment-too-large = { $name } fait { $size }, et une pièce jointe en porte au plus { $limit }
paste-nothing-on-clipboard = il n'y a rien à coller dans le presse-papiers
paste-files-refused =
    le nom d'un fichier copié n'est pas du texte ou contient un saut de ligne : aucun fichier n'a été collé
return-not-pressed =
    cette entrée est arrivée avec d'autres touches, donc ce n'était pas une frappe : appuyez sur Entrée pour envoyer cette ligne, ou Échap pour l'effacer
shell-mode-idle-only =
    le mode shell n'est disponible que sur une invite au repos, donc cette ligne n'a pas été envoyée : elle reste dans la zone de saisie
leave-not-pressed =
    cela est arrivé avec d'autres touches, donc ce n'était pas une frappe : appuyez à nouveau pour quitter
suspend-not-pressed =
    cela est arrivé avec d'autres touches, donc ce n'était pas une frappe : appuyez à nouveau pour suspendre
suspend-failed = impossible de suspendre la session : { $reason }
# Dit sous la zone de saisie pendant le tour que lance le mot seul exit ou quit, ce que d'autres
# agents de terminal laissent activé et qui est ici une invite pour le modèle. Un tour est en cours,
# donc la première façon de partir qu'il nomme est celle qui l'arrête. Affiché à droite de la ligne
# d'indications, où les parties de la ligne sont ajustées à la place qu'il laisse : assez court pour
# que le nom de n'importe quel mode de permission tienne encore à côté sur une ligne de quatre-vingts
# colonnes.
leave-word-sent = Envoyé comme invite ; ctrl-c l'arrête, /exit pour partir
# Dit sous la zone de saisie pendant le tour commencé par une commande tapée avec des mots après elle
# alors qu'elle n'en prend aucun, comme /model suivi d'un nom de modèle. Ces mots font de la ligne
# une invite : elle est partie vers le modèle et la commande ne s'est pas exécutée ; la commande
# seule est ce qui l'exécute. Dessiné à droite de la ligne d'indications comme leave-word-sent, et
# aussi court pour que le mode vi et le nom de n'importe quel mode de permission tiennent à côté sur
# une ligne de quatre-vingts colonnes.
command-sent-as-prompt = Invite envoyée ; ctrl-c l'arrête ; le mot seul l'exécute
prompt-file-unreadable =
    /{ $name } est un fichier d'invite illisible comme texte, donc la ligne n'a pas été envoyée : { $path }
prompt-file-too-large =
    /{ $name } est un fichier d'invite de plus de 64 Kio, donc la ligne n'a pas été envoyée : { $path }
prompt-file-empty =
    /{ $name } est un fichier d'invite vide, donc la ligne n'a pas été envoyée : { $path }
prompt-file-agent-not-a-name =
    /{ $name } est un fichier d'invite dont l'agent n'est pas un seul mot, donc la ligne n'a pas été envoyée : { $path }
prompt-file-model-not-a-name =
    /{ $name } est un fichier d'invite dont le modèle n'est pas un seul mot, donc la ligne n'a pas été envoyée : { $path }
prompt-file-agent-and-model =
    /{ $name } est un fichier d'invite qui nomme un agent et un modèle, alors que la zone de saisie ne tient qu'une forme, donc la ligne n'a pas été envoyée : { $path }
prompt-file-begins-with-a-command =
    /{ $name } est un fichier d'invite qui commence par une commande, ce qu'un fichier ne peut pas lancer, donc la ligne n'a pas été envoyée : { $path }
prompt-file-not-vouched-for =
    /{ $name } est un fichier d'invite de ce projet que rien ne cautionne, donc la ligne n'a pas été envoyée : { $path }
paste-folded = { $lines ->
    [one] [Texte collé #{ $number } +{ $lines } ligne]
   *[other] [Texte collé #{ $number } +{ $lines } lignes]
    }
paste-invisible-removed = { $count ->
    [one] { $count } caractère invisible a été retiré de ce texte collé
   *[other] { $count } caractères invisibles ont été retirés de ce texte collé
    }
cli-prompt-invisible-removed = { $count ->
    [one] { $count } caractère invisible a été retiré de l'invite donnée à -i
   *[other] { $count } caractères invisibles ont été retirés de l'invite donnée à -i
    }
drop-name-not-written =
    le nom d'un fichier déposé ou copié contient un caractère de contrôle ou un caractère qu'un terminal n'affiche pas, donc aucun chemin n'a été écrit dans la commande
kilobytes = { $size } Ko
megabytes = { $size } Mo
gigabytes = { $size } Go


## Exécuter une commande que la personne a tapée

command-thread-stopped = le fil de la commande s'est arrêté de façon inattendue
command-reported-a-failure = la commande a signalé un échec


## Raccourcir une longue conversation

compact-stopped = le résumé a été arrêté ; la conversation est restée telle quelle
compact-ended-unexpectedly = le résumé s'est terminé de façon inattendue
compact-done =
    { $summarised } messages antérieurs résumés, les { $kept } derniers gardés tels quels
compact-nothing-to-do = il n'y a encore rien à résumer
compact-failed = la conversation n'a pas pu être résumée : { $problem }
# Dit par un tour qui a demandé un résumé sans l'obtenir, et qui poursuit avec l'historique qu'il a.
compact-failed-and-continuing = la conversation n'a pas pu être résumée : { $problem } ; poursuite avec le contexte existant
turn-ended-unexpectedly = le tour s'est terminé de façon inattendue
btw-needs-a-question = /btw prend la question à poser, que la conversation ne lira pas
btw-stopped = la question a été arrêtée
btw-ended-unexpectedly = la question s'est terminée de façon inattendue
btw-failed = la question n'a pas pu recevoir de réponse : { $problem }
btw-asked-beside-a-turn = réponse à votre question /btw en cours à côté du tour ; { $chord } ouvre la réponse quand elle est prête
btw-answered-beside-a-turn = votre question /btw a reçu une réponse ; { $chord } l'ouvre

# Ce que la session dit d'une exécution planifiée lancée depuis elle. Le plan, chaque étape et la
# réponse s'affichent au fur et à mesure ; il ne reste donc à dire qu'une exécution commence, où
# elle a été enregistrée, et ce qui a échoué là où quelque chose a échoué. Qu'une exécution ne soit
# pas un tour de la conversation tient au mode et non à cette exécution : cela n'est pas dit ici.
manifest-needs-a-task = /manifest prend la tâche à planifier, comme /manifest résume la documentation
manifest-began = la tâche entière est planifiée d'abord ; la session attend ici jusqu'à la fin de l'exécution
manifest-ended-unexpectedly = l'exécution s'est terminée de façon inattendue
manifest-failed = l'exécution s'est arrêtée : { $problem }
manifest-run-result = le résultat de l'exécution
manifest-recorded = enregistré sous { $id } ; à relire avec bravebot --resume { $id }

# Ce que la session dit de l'exécution d'une recette, un plan que la personne a écrit et conservé
# dans son répertoire d'état : la question posée pour une entrée que la ligne omet, la ligne qui
# annonce le début de l'exécution, et ce que /workflow dit de lui-même.
recipe-ask-title = votre recette pose une question
recipe-ask-header = entrée de recette
recipe-ask-input = { $recipe } a besoin d'une valeur pour { $input }
recipe-began = la recette { $name } s'exécute ; la session attend ici jusqu'à la fin de l'exécution
command-workflow = Exécuter l'une de vos recettes : un plan que vous avez écrit et conservé
workflow-usage = /workflow run prend le nom d'une recette et ses entrées, comme /workflow run tidy note=notes.md
workflow-takes-no-pictures = /workflow ne prend ni image ni fichier : une recette ne consulte aucun planificateur, donc rien ne les lirait
bots-layout-refuses-workflow = /workflow n'est pas disponible dans la disposition bots.
recipe-names = vos recettes : { $names }

# Ce que /init dit quand le projet a déjà le fichier qu'il écrirait.
init-already-there = { $file } existe déjà ici, donc /init n'y touche pas

# Ce que /review dit quand la cible donnée ne désigne rien d'utilisable.
review-usage = Usage : /review [staged | since <réf> | commit <réf> | pr <numéro ou URL>] [ce qu'il faut examiner]

# Ce que /help répond quand il est tapé sans question.
help-usage = Usage : /help <question>, par exemple /help comment arrêter une tâche. Tapez / pour les commandes

# Ce que /changelog écrit au-dessus des notes : la version en cours, ou la plus récente publiée
# quand cette version n'a pas de notes, ou rien quand le programme n'en contient aucune.
changelog-heading = Ce qui a changé dans { $version }
changelog-newest = Aucune note de version n'est incluse pour { $running }. Les plus récentes concernent { $version }
changelog-none = Aucune note de version n'est incluse dans ce programme

# Ce que la session dit d'une définition qu'une personne a désignée avec /agent. Chaque nom ici a
# été résolu par la session depuis une source que quelqu'un a approuvée ; il peut donc être affiché,
# mais n'est jamais proposé en complétion.
agent-needs-a-task = /agent { $name } prend la tâche à faire, comme /agent { $name } relis le diff
agent-resolved = cette session a résolu { $names } ; désignez-en une avec /agent <nom> <tâche>
# Ce que `/agent <nom> details` dit d'une définition : les deux exécutions côte à côte. Rien ne
# démarre et rien n'est envoyé. Les noms d'outils sont ceux du programme, et ceux des outils d'un
# serveur sont écrits comme un tour les propose (mcp__<serveur>__<outil>).
agent-details-heading = { $name } ({ $kind }, depuis { $origin })
agent-details-direct = désignée par vous, elle reçoit : { $tools }
agent-details-delegated = démarrée par un planificateur, elle reçoit : { $tools }
agent-details-no-delegated-run = un planificateur ne la démarre pas : il n'y a pas d'exécution déléguée à comparer
agent-details-no-tools = aucun outil
agent-details-writes-nowhere = elle n'écrit nulle part
agent-details-writes-working-directory = elle écrit dans votre répertoire de travail
agent-details-writes-working-directory-limited = elle écrit dans votre répertoire de travail, seulement les fichiers que couvrent ses lignes writes
agent-details-writes-working-directory-limited-programs = elle écrit dans votre répertoire de travail, seulement les fichiers que couvrent ses lignes writes, une limite qui ne couvre pas ce qu'écrivent les programmes
agent-details-writes-own-checkout = elle écrit dans une copie de travail qui lui est propre
agent-details-writes-own-checkout-limited = elle écrit dans une copie de travail qui lui est propre, seulement les fichiers que couvrent ses lignes writes
agent-details-writes-own-checkout-limited-programs = elle écrit dans une copie de travail qui lui est propre, seulement les fichiers que couvrent ses lignes writes, une limite qui ne couvre pas ce qu'écrivent les programmes
agent-details-difference-direct = { $tool } est proposé quand vous la désignez et pas à un délégué : { $why }
agent-details-difference-delegated = { $tool } est proposé à un délégué et pas quand vous la désignez
agent-details-why-session-only = il agit sur votre session : aucun délégué ne le reçoit
agent-details-why-own-checkout = un délégué qui reçoit sa propre copie de travail n'appelle pas de serveur de langage
agent-details-why-answer-shape = sa définition déclare une forme de réponse, donc un délégué n'est interrogé qu'une fois et n'a aucun outil
agent-details-servers-unsettled = les outils de { $servers } ne sont pas listés, car personne n'a encore été interrogé sur les outils de ce serveur
agent-details-why-held-back = votre session ne l'a pas chargé, et un délégué reçoit la liste d'outils de votre session sans pouvoir le charger lui-même
agent-details-why-asked-every-call = son serveur est déclaré comme devant vous interroger à chaque appel, et un délégué ne peut pas vous interroger
agent-details-why-nothing-to-load = un délégué de cette définition n'a rien à charger avec lui
agent-details-why-other = la liste d'outils d'un délégué l'écarte
agent-details-unavailable = { $name } ne peut pas être montrée : rien n'a pu être établi sur ce qu'elle recevrait
agent-no-such-definition = aucune définition ne s'appelle { $name } ; cette session a résolu { $names }
# Affiché au-dessus d'une réponse d'un tour désigné. Le nom est celui que le pilote a trouvé, jamais
# ce que la réponse dit d'elle-même.
agent-answered = { $name } a répondu
session-working-under =
    chaque tour est adressé à { $definition } ; /agent <nom> <tâche> en désigne une autre pour un tour
# Dit quand une session reprise avait été démarrée sous une définition qui ne peut plus servir. La
# raison suit à la ligne suivante. Le nom est celui que le pilote a enregistré depuis --agent.
session-working-under-by-setting =
    le réglage agent a choisi cette définition ; --agent <nom> en choisit une autre pour la session
session-addressed-elsewhere = { $definition } a répondu dans « { $title } » { $when } : { $reply }
session-addressed-elsewhere-unanswered = { $definition } a été sollicitée dans « { $title } » { $when } et n'a pas répondu
session-addressed-elsewhere-more =
    { $count ->
        [one] et 1 autre tour ; /resume liste les sessions
       *[other] et { $count } autres tours ; /resume liste les sessions
    }
session-agent-setting-gone =
    le réglage agent désigne { $definition }, que cette session n'a pas résolue : chaque tour est
    celui de la session elle-même, avec les outils et le modèle qu'elle aurait sans --agent
session-recorded-definition-gone =
    cette session avait été démarrée sous { $definition }, et la restriction est levée : chaque tour
    à partir d'ici est celui de la session elle-même, avec les outils et le modèle qu'elle aurait
    sans --agent
session-model-is-the-definitions =
    chaque tour est adressé à { $definition }, qui demande { $model }, donc /model n'a rien à
    changer ; lancez bravebot sans --agent pour choisir un modèle
agent-model-outranked =
    { $definition } a demandé { $model }, et --model l'emporte, donc cette exécution a demandé le
    modèle nommé par la ligne de commande
agent-style-not-used =
    le style { $style } n'a pas été utilisé : son fichier n'est pas de confiance ou n'est plus un
    style, donc ce tour s'est ouvert avec les mots habituels
agent-skill-mode-not-used =
    le mode { $skill } n'a pas été appliqué : sa compétence est introuvable ou n'est pas de confiance,
    donc ce tour s'est déroulé sans lui
agent-checkout-not-applied =
    { $definition } demande une copie de travail à part, que seuls ses délégués reçoivent, donc ce
    tour travaille dans votre répertoire de travail


## L'écran d'accueil

opening-confinement = confinement disponible : { $level }
opening-network-closed = réseau fermé
opening-filesystem-rules = règles de fichiers en vigueur
opening-path-sockets-reachable = les programmes atteignent les sockets avec un chemin : D-Bus, agent SSH, docker.sock
opening-invitation = Posez une question sur cet espace de travail.
opening-tip-of-the-day = Conseil du jour
tip-shell-mode-title = Exécutez vos propres commandes shell avec ! ou !!
tip-shell-mode-body = Commencez une ligne par ! dans le terminal pour exécuter une commande shell et partager sa sortie avec le modèle, ou utilisez !! pour garder la sortie à l'écran hors du contexte du modèle.
tip-rewind-and-hunks-title = Annulez un tour complet ou un bloc de diff précis
tip-rewind-and-hunks-body = Utilisez /undo ou /rewind pour revenir à un tour précédent, ou /hunks pour annuler un bloc de diff sans perdre le reste d'une modification.
tip-manifest-mode-title = Planifiez une fois et exécutez en sûreté avec le mode Manifest
tip-manifest-mode-body = Pour un traitement par lot sur des entrées non fiables, le mode Manifest planifie chaque étape avant toute lecture. Vous approuvez le plan une fois et il s'exécute sans autre décision du modèle.
tip-vetting-title = Vérifiez le contenu en quarantaine avant de le promouvoir
tip-vetting-body = Lorsque des pages web, PDF ou fichiers non fiables sont en quarantaine, un second modèle peut les inspecter pour détecter une injection de prompt avant toute promotion dans le contexte.
tip-file-watches-title = Surveillez des fichiers pour lancer des tours automatiques
tip-file-watches-body = Configurez une surveillance pour qu'une modification de fichier déclenche automatiquement un tour, utile pour la revue continue ou les tests.
tip-audit-trail-title = Consultez chaque décision de confiance et d'approbation
tip-audit-trail-body = Chaque lecture, écriture, requête réseau et approbation est enregistrée dans un journal d'audit indiquant pourquoi une action a été exécutée ou refusée.
tip-permission-modes-title = Adaptez le mode d'autorisation à votre tâche
tip-permission-modes-body = Basculez entre les modes Demander, Accepter les modifications et Plan. Le mode Plan explore le dépôt et propose des changements, et refuse ses outils d'écriture de fichiers. Une commande que vous approuvez peut tout de même modifier des fichiers.
tip-permission-rules-title = Pré-approuvez ou bloquez des actions avec des règles
tip-permission-rules-body = Ajoutez des règles d'autorisation dans settings.json pour autoriser des commandes de test fiables ou bloquer des chemins sensibles entre les sessions.
tip-sandbox-controls-title = Confinez les commandes et nettoyez les identifiants
tip-sandbox-controls-body = Par défaut, les commandes lancées par l'outil run s'exécutent dans un bac à sable, et les identifiants détenus par bravebot ainsi que les variables nommées dans vos paramètres sont retirés de leur environnement. Le reste de votre environnement est hérité : listez dans run.scrubEnv ce que vous voulez aussi retenir.
tip-custom-agents-title = Créez des bots et délégués spécialisés
tip-custom-agents-body = Définissez des agents réutilisables avec leurs instructions, limites d'outils, modèle et copie de travail isolée, puis appelez-les avec @.
tip-hooks-title = Automatisez vos vérifications avec les hooks
tip-hooks-body = Attachez vos commandes aux événements de session, de tour, d'outil ou d'approbation pour lancer formateurs, linters ou notifications automatiquement.
tip-incognito-title = Utilisez le mode incognito pour les sessions sensibles
tip-incognito-body = Démarrez une session incognito lorsqu'aucun historique, enregistrement de session ou fichier d'audit ne doit être écrit sur le disque.
tip-context-attachments-title = Joignez fichiers et images par @, copier-coller ou glisser-déposer
tip-context-attachments-body = Tapez @chemin pour joindre des fichiers, collez une image du presse-papiers ou glissez-déposez un fichier : chaque pièce reçoit un libellé de confiance explicite.
tip-session-fork-title = Dupliquez une session pour explorer une autre piste
tip-session-fork-body = Dupliquez une conversation depuis un prompt précédent pour tester une autre approche sans perdre le fil d'origine, ou transférez un résumé vers une nouvelle discussion.
tip-mcp-connectors-title = Connectez Brave Browser, GitHub, Gmail ou Calendar
tip-mcp-connectors-body = Ajoutez des serveurs MCP confinés avec approbation par outil pour lire onglets, tickets ou courriels sans exposer de contenu non fiable au planificateur.
tip-plugins-title = Installez des plugins regroupant compétences, hooks et agents
tip-plugins-body = Installez un plugin depuis un dossier ou une URL git et passez en revue chaque compétence, hook et serveur MCP avant de l'activer.
tip-skills-and-instructions-title = Partagez vos conventions dans AGENTS.md et des compétences
tip-skills-and-instructions-body = Placez un fichier AGENTS.md dans votre dépôt pour les consignes permanentes, ou regroupez vos workflows dans des compétences réutilisables.
tip-reasoning-effort-title = Ajustez l'effort de raisonnement avec /effort
tip-reasoning-effort-body = Augmentez l'effort de raisonnement pour le débogage complexe ou l'architecture, ou réduisez-le pour les modifications simples et rapides.
tip-local-models-title = Exécutez localement avec Ollama, LM Studio ou llama-server
tip-local-models-body = Connectez Bravebot à un serveur de modèle local afin que les requêtes traitées par ce modèle restent sur votre machine.
tip-prompt-queue-and-vi-title = Mettez des prompts en file et éditez en mode vi
tip-prompt-queue-and-vi-body = Ajoutez des prompts suivants pendant qu'un tour s'exécute, ou passez aux raccourcis vi dans /config pour l'édition modale.
tip-headless-automation-title = Automatisez Bravebot sans interface ou depuis un éditeur
tip-headless-automation-body = Envoyez des tâches à bravebot avec sortie JSON structurée pour la CI, les exécutions planifiées ou les intégrations d'éditeur via ACP.
tip-how-it-works-title = Protection structurelle contre l'injection de prompt
tip-how-it-works-body = Le contenu non fiable issu du web, des fichiers ou des serveurs MCP est transporté par le pilote sans jamais entrer dans le contexte du planificateur.


## Ce qu'un tour a fait, dans les mots qui ouvrent une ligne de transcription

verb-read-file = Lire
verb-list-files = Lister
verb-search = Chercher
verb-read-git = Historique
verb-repo-map = Cartographier
verb-lsp = Consulter
verb-write-file = Écrire
verb-edit-file = Modifier
verb-apply-checkout = Appliquer
verb-todo-write = Planifier
verb-spawn-processor = Processeur isolé
verb-load-skill = Compétence
verb-search-skills = Chercher une compétence
verb-load-tool = Charger
verb-ask-user = Demander
verb-request-path = Accéder
verb-run = Exécuter
verb-read-output = Lire la sortie
verb-vet-content = Vérifier
verb-fetch-url = Récupérer
verb-download-url = Télécharger
verb-image-generate = Générer une image
verb-job-output = Tâche
verb-spawn-agent = Déléguer
verb-schedule-next = Programmer
verb-watch-file = Surveiller
verb-advisor = Conseiller
verb-propose-plan = Planifier
verb-message-session = Message
verb-team-board = Équipe
verb-work-items = Travail
verb-wait-for-message = Attente
verb-remember = Retenir
verb-propose-rule = Proposer
verb-set-link = Lier
verb-recall = Retrouver
verb-mcp-call = MCP
verb-unknown = Outil


## Où a atterri ce qu'un appel a produit, dit en fin de ligne

landed-in-the-planner = lu dans le contexte du planificateur
landed-quarantined =
    pas dans le contexte du planificateur ; seul un processeur isolé peut être envoyé le lire
landed-reserved = lu par rien : seul son nom est connu
reach-no-model = dans le contexte d'aucun modèle : rien ne peut être envoyé lire ceci

# How many calls a delegate has made, where its block shows only the last few.
delegate-more-calls = { $count } appels jusqu'ici
delegate-model-needs-sign-in =
    { $definition } a demandé { $model }, qui exige d'abord une connexion : il n'a pas été lancé
delegate-model-substituted = { $definition } a demandé { $model } et un autre modèle a répondu
plan-model-unavailable =
    { $model } est défini comme modèle de planification mais ne peut pas être utilisé ici (aucun service configuré n'y répond, il exige une connexion, les paramètres gérés de cette machine l'interdisent, ou il cherche sur le web avant de répondre) : ce tour utilise le modèle de la session
summary-model-needs-sign-in =
    { $model } est défini comme modèle de résumé et exige d'abord une connexion : rien n'a été envoyé
summary-model-refused =
    { $model } est défini comme modèle de résumé et les réglages gérés de cette machine ne
    l'autorisent pas, ou il cherche sur le web avant de répondre : rien n'a été envoyé
summary-model-not-served =
    { $model } est défini comme modèle de résumé et aucun service configuré ne le sert : rien n'a
    été envoyé
processor-model-needs-sign-in =
    { $model } est défini comme modèle de traitement et exige d'abord une connexion : rien n'a été envoyé
processor-model-refused =
    { $model } est défini comme modèle de traitement et les réglages gérés de cette machine ne
    l'autorisent pas : rien n'a été envoyé
processor-model-not-served =
    { $model } est défini comme modèle de traitement et aucun service configuré ne le sert : rien n'a
    été envoyé
processor-model-substituted = Un processeur a demandé { $model } et un autre modèle a répondu
set-link-recorded-issue = lien de ticket enregistré : { $url }
set-link-recorded-pull-request = lien de demande de fusion enregistré : { $url }
team-message-sent-to-many = { $total ->
    [one] message envoyé à { $accepted } sur { $total } tâche
   *[other] message envoyé à { $accepted } sur { $total } tâches
    }

tool-picture = { $bytes ->
    [one] une image, { $media }, { $bytes } octet, gardée sous { $slot } et tenue hors de portée du modèle
   *[other] une image, { $media }, { $bytes } octets, gardée sous { $slot } et tenue hors de portée du modèle
    }
tool-pdf = { $bytes ->
    [one] un PDF, { $bytes } octet, gardé sous { $slot } et tenu hors de portée du modèle
   *[other] un PDF, { $bytes } octets, gardé sous { $slot } et tenu hors de portée du modèle
    }
tool-picture-attached = { $bytes ->
    [one] une image, { $media }, { $bytes } octet, lue dans un dossier de confiance et jointe pour le modèle sous { $slot }
   *[other] une image, { $media }, { $bytes } octets, lue dans un dossier de confiance et jointe pour le modèle sous { $slot }
    }
tool-pdf-attached = { $bytes ->
    [one] un PDF, { $bytes } octet, lu dans un dossier de confiance et joint pour le modèle sous { $slot }
   *[other] un PDF, { $bytes } octets, lu dans un dossier de confiance et joint pour le modèle sous { $slot }
    }
tool-picture-look = Demandez au modèle de l'écrire dans un fichier que vous pouvez ouvrir, ou d'utiliser vet_content dessus, ce qui vous interroge sur une copie avant que le modèle la voie.
tool-picture-look-vets = Demandez au modèle d'utiliser vet_content dessus, ce qui vous interroge sur une copie avant que le modèle la voie.
tool-picture-look-writes = Demandez au modèle de l'écrire dans un fichier que vous pouvez ouvrir.
tool-picture-look-neither = Le modèle n'a aucun outil qui l'écrive dans un fichier ou qui vous en présente une copie : il n'y a donc aucun moyen de l'ouvrir d'ici.
tool-picture-look-delegate-writes = Le délégué ne peut pas vous demander de l'examiner. Il peut l'écrire dans un fichier que vous pouvez ouvrir.
tool-picture-look-delegate = Le délégué ne peut pas vous demander de l'examiner et n'a aucun outil qui écrive un fichier : il n'y a donc aucun moyen de l'ouvrir d'ici.
write-picture-source = { $bytes ->
    [one] { $slot } ({ $media }, { $bytes } octet)
   *[other] { $slot } ({ $media }, { $bytes } octets)
    }
delegate-skills-not-found =
    { $count ->
        [one] { $definition } nomme une compétence que cette session n'a pas trouvée, si bien qu'elle n'est pas proposée à son délégué : { $skills }
       *[other] { $definition } nomme des compétences que cette session n'a pas trouvées, si bien qu'elles ne sont pas proposées à son délégué : { $skills }
    }
delegate-skills-kept-from-the-planner =
    { $count ->
        [one] { $definition } nomme une compétence que son fichier garde hors de portée du planificateur, si bien qu'elle n'est pas proposée à son délégué : { $skills }
       *[other] { $definition } nomme des compétences que leurs fichiers gardent hors de portée du planificateur, si bien qu'elles ne sont pas proposées à son délégué : { $skills }
    }
delegate-servers-not-found =
    { $count ->
        [one] { $definition } nomme un serveur MCP que cette session n'a pas joint, si bien que son délégué s'en passe : { $servers }
       *[other] { $definition } nomme des serveurs MCP que cette session n'a pas joints, si bien que son délégué s'en passe : { $servers }
    }
delegate-spawns-not-found =
    { $count ->
        [one] { $definition } nomme un délégué que cette session n'a pas résolu, si bien que son délégué ne peut pas le démarrer : { $names }
       *[other] { $definition } nomme des délégués que cette session n'a pas résolus, si bien que son délégué ne peut pas les démarrer : { $names }
    }
delegate-servers-declared = { $definition } déclare un serveur MCP dans sa ligne mcpServers, ce que seul ~/.bravebot/mcp.json peut faire, si bien que son délégué n'appelle aucun serveur MCP
delegate-rounds-not-a-count =
    { $definition } a été ignoré : son nombre de cycles (rounds) doit être un entier supérieur à zéro
delegate-budget-not-a-count =
    { $definition } a été ignoré : son budget (budget) doit être un nombre de jetons supérieur à zéro, comme 500k ou 2m
delegate-answer-not-a-shape =
    { $definition } a été chargé sans forme de réponse : sa ligne de réponse (answer) n'est pas une forme de champs, chacun une énumération, un nombre ou un entier dans un intervalle, un booléen, un identifiant, ou une courte liste de ceux-ci
delegate-answer-not-owned =
    { $definition } a été ignoré : une forme de réponse (answer) n'est lue que d'une définition dans ~/.bravebot/agents
delegate-worker-not-owned =
    { $definition } a été ignoré : une ligne acp n'est lue que d'une définition dans ~/.bravebot/agents
delegate-worker-not-a-worker =
    { $definition } a été ignoré : une définition avec une ligne acp nomme un agent externe déclaré, a kind: reader, et n'a aucune ligne que seul un délégué de ce programme peut suivre
delegate-worker-not-declared =
    le délégué { $definition } n'a pas été exécuté : aucun agent externe nommé { $alias } n'est déclaré sous acpWorkers dans vos réglages
delegate-worker-not-for-a-delegate =
    le délégué { $definition } n’a pas été lancé : seul le tour lui-même peut envoyer une tâche à { $alias }
delegate-worker-not-approved =
    le délégué { $definition } n'a pas été exécuté : l'envoi de sa tâche à { $alias } n'a pas été approuvé
delegate-worker-cannot-ask =
    le délégué { $definition } n'a pas été exécuté : ce client ne peut pas vous demander d'envoyer sa tâche à { $alias } ; lancez-le depuis le client en terminal
delegate-worker-not-started =
    le délégué { $definition } n'a pas été exécuté : { $alias } n'a pas été démarré : { $reason }
delegate-worker-not-confined-here =
    cette machine ne peut pas confiner un agent externe comme il doit l'être
delegate-worker-directory-not-text =
    le nom du répertoire de travail n'est pas un texte que le protocole peut transporter
delegate-worker-workspace-holds-scratch =
    l'espace de travail contient le répertoire que l'agent écrirait
delegate-worker-workspace-holds-credentials =
    l'agent lit l'espace de travail, et celui-ci contient des identifiants
delegate-worker-error-reply =
    le délégué { $definition } n'a pas terminé : { $alias } a répondu par une erreur
delegate-worker-exited =
    le délégué { $definition } n'a pas terminé : { $alias } s'est arrêté ou a fermé sa sortie avant de répondre
delegate-worker-timed-out =
    le délégué { $definition } n'a pas terminé : { $alias } a dépassé son délai
delegate-worker-stopped =
    le délégué { $definition } a été arrêté avant la réponse de { $alias }
delegate-worker-unusable =
    le délégué { $definition } n'a pas terminé : ce que { $alias } a envoyé n'est pas le Agent Client Protocol que parle cette version
delegate-worker-cut =
    la réponse de { $alias } dépassait { $limit } octets, et la suite a été omise
delegate-worker-describes =
    Envoie la tâche du délégué { $definition } à cet agent externe. L'agent s'exécute dans son propre programme, confiné à ce que vos réglages déclarent pour lui.
delegate-worker-asks-header =
    { $alias } demande une autorisation
delegate-answer-names-no-definition =
    --answer-shape nomme { $definition }, qui n'est pas une définition de cette exécution, donc aucune forme de réponse n'a été fixée pour elle
organization-agent-unknown = l'organisation { $organization } mentionne { $agent }, qui n'est ni une définition ni un type de délégué de cette exécution
organization-recorded = cette exécution est limitée à l'organisation { $organization } et enregistrée sous { $record }
organization-not-recorded = cette exécution est limitée à l'organisation { $organization }, mais aucun enregistrement n'a pu en être écrit
delegate-rounds-held =
    { $definition } demande { $asked } cycles, plus que les { $most } permis à un { $kind } : son délégué en reçoit { $most }
delegate-memory-not-kept =
    { $definition } ne garde aucune mémoire : sa ligne memory indique { $value }, et seuls project et local en gardent une
delegate-memory-not-a-slug =
    { $definition } ne garde aucune mémoire : une définition qui en garde une doit avoir un nom fait de lettres minuscules et de chiffres, en suites reliées par des tirets simples, de 64 caractères au plus
delegate-memory-in-home =
    { $count ->
        [one] 1 définition d'agent ne garde aucune mémoire parce que le répertoire de travail de cette session est votre répertoire personnel, ou est ~/.bravebot ou se trouve dedans. Lancez bravebot dans un répertoire de projet pour lui en donner une
       *[other] { $count } définitions d'agent ne gardent aucune mémoire parce que le répertoire de travail de cette session est votre répertoire personnel, ou est ~/.bravebot ou se trouve dedans. Lancez bravebot dans un répertoire de projet pour leur en donner une
    }
delegate-isolation-not-read =
    { $definition } est chargé sans copie de travail à part : sa ligne isolation indique { $value }, et seuls checkout et worktree en demandent une
delegate-mode-not-a-use =
    { $definition } n'est pas chargé : sa ligne mode doit valoir primary, subagent ou all
delegate-effort-not-a-level =
    { $definition } demande l'effort { $effort }, qui n'est aucun de { $levels }, donc son délégué garde l'effort du tour qui le lance
delegate-writes-not-read =
    { $count ->
        [one] { $definition } a un motif writes illisible ici, qui ne couvre donc aucun fichier : { $patterns }. Son délégué ne peut écrire que ce que couvrent les autres motifs, et aucun fichier s'il n'y en a pas
       *[other] { $definition } a des motifs writes illisibles ici, qui ne couvrent donc aucun fichier : { $patterns }. Son délégué ne peut écrire que ce que couvrent les autres motifs, et aucun fichier s'il n'y en a pas
    }
delegate-restriction-not-applied =
    { $count ->
        [one] { $definition } déclare { $keys }, que rien ici n'applique : son délégué n'est donc pas restreint par cette clé. Une ligne tools nomme les outils que le délégué peut appeler, et son kind décide s'il peut lancer des programmes ou écrire des fichiers
       *[other] { $definition } déclare { $keys }, dont rien ici n'applique aucune : son délégué n'est donc pas restreint par ces clés. Une ligne tools nomme les outils que le délégué peut appeler, et son kind décide s'il peut lancer des programmes ou écrire des fichiers
    }
delegate-checkout-reader =
    { $definition } est chargé sans copie de travail à part : c'est un reader, et un reader n'en reçoit jamais
delegate-memory-in-checkout =
    { $definition } ne garde sa mémoire que dans un tour lancé avec /agent : chacun de ses délégués travaille dans une copie de travail à part, qui n'en garde aucune

## Regarder ce que fait un delegue

# Le pied de page de la vue d'un delegue. Le genre et le numero sont les mots du pilote, jamais
# ceux du modele.
watching-footer = delegue { $kind } { $number }
watching-footer-job = arrière-plan { $name }
watching-working = au travail
watching-stopping = arret en cours
watching-answered = a repondu
watching-failed = n'a pas termine
watching-position = { $at } sur { $total }
watching-keys = q ferme  ·  n / p un autre delegue
watching-keys-one = q ferme
watching-keys-back = q revient  ·  n / p un autre delegue
watching-keys-stop = x l'arrete  ·  i le guide
watching-guidance = Guider · Entrée envoie · Échap annule
watching-guidance-full = Boîte pleine · Entrée réessaie
watching-guidance-limit = Ligne pleine · Retour pour corriger
watching-guidance-ended = Délégué terminé · Échap ferme
watching-guidance-unread = Consigne non lue :
watching-nothing-yet = rien pour l'instant
board-title = Tableau de l’essaim
board-target = { $running } en cours · cible { $target }
board-hold = nouveaux démarrages suspendus
board-target-keys = 0–64 Entrée fixer la cible · 0 suspendre
board-target-entry = Cible : { $digits }  ·  0–64 Entrée appliquer  ·  0 suspendre  ·  Retour corriger  ·  Échap fermer
board-release-report = Indique le résultat des tâches du tableau dont le démarrage a été autorisé.
board-hint = { $chord } tableau
board-keys = ↑↓ défiler  ·  PgUp/PgDn page  ·  Échap fermer
board-waiting = En attente
board-running = En cours
board-finished = Terminé
board-failed = Échec
board-stopped = Arrêté
board-delegate = délégué { $id }
board-elapsed = { $seconds }s
board-slot = prêt, en attente d’un délégué libre
board-dependencies = en attente de { $ids }
board-paths = Chemins bloqués
board-retry-key = r choisir une tâche à relancer
board-retry-next = r tâche suivante  ·  ↓ défiler  ·  Échap annuler
board-retry-confirm = y relancer  ·  r tâche suivante  ·  Échap annuler
board-retry-question = Relancer la tâche { $id } ({ $status }) sur ce tableau ?
board-retry-warning = Les écritures ou actions externes précédentes peuvent déjà avoir pris effet et risquent de se répéter.
board-retry-affected = Tâches en attente de celle-ci : { $ids }
board-retry-none = Aucune tâche n’attend celle-ci.
board-retry-history = Tentatives précédentes : { $statuses }
board-retry-report = Indique le résultat de la relance de la tâche { $id } et des tâches qui en dépendent.
board-retry-unavailable = Cette tentative ne peut plus être relancée.

# La liste de tous les delegues lances par ce tour, la session au-dessus d'eux.
watching-list-title = delegues
watching-list-keys = haut / bas deplace  ·  entree ouvre  ·  q ferme
# La premiere ligne de la liste : la conversation d'ou viennent les delegues.
watching-list-session = session
watching-list-session-detail = retour a la conversation
watching-calls = { $count ->
    [one] { $count } appel
   *[other] { $count } appels
    }
# Dit sur la ligne du bas une fois que la vue a quelque chose a ouvrir, la seule ligne qui survit
# au tour qui l'a dessinee. Le compte y est car une touche sans rien derriere ne vaut pas la
# peine. Le compte est celui des questions posees a cote et des delegues, que la touche ouvre. Ce
# que les commandes ont affiche s'ouvre par /outputs et a son propre compte.
watching-hint = { $chord } { $count } a ouvrir
# Dit sur la ligne du bas tant qu'une commande attendue par le tour peut passer en arrière-plan,
# et retiré dès qu'elle se termine ou y passe. Court, car il partage la ligne avec tout le reste.
background-hint = { $chord } en arrière-plan
# Dit sur la ligne du bas tant que la vue est remontée au-dessus de la fin, et retiré dès qu'elle y
# revient.
held-hint = { $count ->
    [one] figée, { $count } ligne en dessous  ·  { $chord } pour revenir
   *[other] figée, { $count } lignes en dessous  ·  { $chord } pour revenir
    }
# Le bouton en bas de la transcription tant que la vue est remontée au-dessus de la fin
# (VIEW-45) : ses mots avec le nombre de lignes en dessous de la vue, et ses mots seuls là où la
# place manque pour le nombre.
jump-to-bottom = ↓ Aller en bas
jump-to-bottom-rows = { $count ->
    [one] ↓ Aller en bas  ·  { $count } ligne en dessous
   *[other] ↓ Aller en bas  ·  { $count } lignes en dessous
    }
# Dit sur la ligne du bas tant qu'une tâche en arrière-plan tourne, et retiré quand la dernière se
# termine.
jobs-hint = { $count ->
    [one] 1 en arrière-plan
   *[other] { $count } en arrière-plan
    }
# La ligne au-dessus de la zone de saisie quand un tour est fini et que quelque chose continue sans
# que personne ne tape : une boucle, une ligne que /after retient, une surveillance de fichier ou une
# tâche en arrière-plan. Le libellé ouvre la ligne, et le renvoi la ferme là où elle tient en entier.
standing-label = toujours actif
standing-pointer = clic ou /status pour la liste
standing-watches = { $count ->
    [one] surveille 1 fichier
   *[other] surveille { $count } fichiers
    }
# Les tâches en arrière-plan dans la ligne au-dessus de la zone de saisie, dites comme ce qui se passe
# et non comme l'endroit où elles sont, puisque la ligne au-dessus dit que le tour est terminé.
standing-jobs = { $count ->
    [one] 1 tâche en arrière-plan en cours
   *[other] { $count } tâches en arrière-plan en cours
    }
# Où en est une tâche en arrière-plan, dans la vue qu'ouvre sa ligne et dans /status. La durée vient
# de l'horloge de ce côté, comptée depuis le lancement de la ligne.
job-running = en cours depuis { $ran_for }
job-ended-with-turn = arrêtée à la fin du tour
# Où en est une tâche entre /jobs stop et la prochaine étape du tour, qui est le moment où il
# l'arrête.
job-stopping = en cours d'arrêt
# Le nom d'une tâche en arrière-plan lancée par un délégué : chaque délégué numérote ses tâches
# depuis un.
job-of-delegate = { $name } du délégué { $number }
# Une ligne de /jobs. Le nom est celui que prend /jobs stop.
jobs-listed = { $name } : { $command }, { $standing }
# Une ligne de /jobs pour une tâche d'un délégué, nommée comme la prend /jobs stop : le nom de la
# tâche, puis le numéro du délégué, comme dans job:1 d2.
jobs-listed-of-delegate = { $name } { $number } : { $command }, { $standing }, lancée par le délégué { $number }
jobs-none =
    il n'y a aucune tâche en arrière-plan à lister. Un tour en lance une quand il exécute une
    commande en arrière-plan, et /jobs liste les tâches d'un tour jusqu'au début du suivant
jobs-no-such = il n'y a pas de tâche { $name } à arrêter. /jobs liste celles qui existent
jobs-already-ended = { $name } est déjà terminée
job-stop-asked = { $name } sera arrêtée à la prochaine étape du tour
job-stop-already-asked = { $name } est déjà en cours d'arrêt
jobs-command-takes =
    /jobs liste les tâches en arrière-plan de ce tour, et /jobs stop <nom> en arrête une. Une
    tâche d'un délégué prend aussi le numéro du délégué, comme dans /jobs stop job:1 d2
panel-hint = { $chord } infos
panel-hide = { $chord } masquer le panneau
panel-too-narrow = Le panneau d'informations demande un terminal d'au moins { $columns } colonnes.
# Laissé dans la transcription par le premier /caffeinate, qui n'active encore rien.
caffeinate-explained =
    /caffeinate empêche l'ordinateur de se mettre en veille pendant qu'un tour s'exécute ou qu'une
    boucle attend son prochain passage, et le laisse se rendre en veille dès que plus rien n'est en
    attente. L'écran peut quand même s'éteindre et se verrouiller, mais la machine continue de
    tourner, vos identifiants dessus, pendant votre absence. Ne l'activez que là où la politique de
    votre appareil l'autorise. Tapez /caffeinate de nouveau pour l'activer.
# Laissé dans la transcription quand /caffeinate s'active, et quand il se désactive.
caffeinate-on = l'ordinateur reste éveillé pendant qu'un tour s'exécute ou qu'une boucle attend
caffeinate-off = l'ordinateur peut de nouveau se mettre en veille
# Laissé dans la transcription quand /thinking s'active, et quand il se désactive.
thinking-on = la réflexion du modèle s'affiche à mesure qu'elle arrive, pour cette session seulement
thinking-off = la réflexion du modèle est masquée
# Le titre au-dessus de la réflexion du modèle pendant qu'elle arrive.
transcript-thinking = réflexion
# Laissé dans la transcription quand le programme qui empêche la veille n'a pas pu démarrer, ce qui
# désactive /caffeinate.
caffeinate-unavailable = /caffeinate est indisponible : `{ $program }` n'a pas pu être démarré ({ $reason })
# Laissé dans la transcription quand ce programme s'est arrêté de lui-même, ce qui désactive
# /caffeinate.
caffeinate-ended = /caffeinate est désactivé : `{ $program }` a cessé de garder l'ordinateur éveillé
open-listed = { $count ->
    [one] 1 lien dans la dernière réponse qui en a un :
   *[other] { $count } liens dans la dernière réponse qui en a :
    }
open-item = { $number }. { $link }
open-more = { $count ->
    [one] et 1 de plus, qu'aucun numéro n'ouvre : saisissez-le après /open
   *[other] et { $count } de plus, qu'aucun numéro n'ouvre : saisissez-en un après /open
    }
open-none = Aucune réponse n'a d'adresse web ni de chemin de fichier
open-list-first = listez d'abord les liens avec /open, puis ouvrez-en un par son numéro
open-no-such =
    { $links ->
        [0] il n'y a pas de lien { $number } ; la dernière liste n'en avait aucun
        [one] il n'y a pas de lien { $number } ; la dernière liste avait 1 lien
       *[other] il n'y a pas de lien { $number } ; la dernière liste avait { $links } liens
    }
open-not-while-working =
    un fichier s'affiche quand rien ne tourne, car ses lignes vont à la fin de la transcription, où
    le travail écrit ; saisissez la commande de nouveau à ce moment
open-edit-an-address = une adresse s'ouvre dans le navigateur, pas dans un éditeur : utilisez /open <numéro>
open-edit-not-while-working =
    un éditeur prend le terminal, sur lequel le travail en cours dessine ; saisissez la commande de
    nouveau quand rien ne tourne
open-not-an-address =
    ce n'est pas une adresse à ouvrir : seule une adresse web avec un hôte, en http ou https et en
    ASCII simple, s'ouvre
open-takes =
    /open liste les liens de la dernière réponse, /open <numéro>, /open <adresse> ou /open <chemin>
    en ouvre un, et /open edit <numéro> ou /open edit <chemin> ouvre un fichier dans votre éditeur
panel-session = Session
panel-worktree = Arbre de travail
panel-model = Modèle
panel-goal = Objectif
panel-goal-paused = suspendu
panel-context = Contexte
panel-language-servers = Serveurs de langage
panel-mcp-servers = Serveurs MCP
panel-plan = Plan
panel-pull-requests = Pull requests
panel-issues = Tickets
# La dernière ligne d'une section du panneau d'informations coupée à la place disponible : le nombre de lignes laissées de côté.
panel-more-references = +{ $count } de plus
panel-model-this-project = ce projet
panel-model-this-session = cette session seulement
panel-effort = effort { $level }
panel-spent = { $tokens } cette session
panel-cache-read = cache lu { $tokens }
panel-cache-written = cache écrit { $tokens }
panel-cache-given-up = cache désactivé, refusé par le modèle
# Là où le panneau d'informations n'a pas la place du plan entier, une ligne après celles qu'il dessine dit combien
# de lignes de chaque sorte il a laissées de côté.
panel-hidden-to-do = +{ $count } à faire
# Les lignes marquées en attente sont ouvertes mais leur prochaine étape n'est pas au planificateur : elles sont comptées à part de celles qui restent à faire.
panel-hidden-waiting = +{ $count } en attente
panel-hidden-done = { $count ->
    [one] +{ $count } terminée
   *[other] +{ $count } terminées
    }
panel-hidden-cancelled = { $count ->
    [one] +{ $count } annulée
   *[other] +{ $count } annulées
    }
# Le plan du panneau d'informations nomme la touche qui l'affiche en entier, comme sa dernière ligne nomme celle qui masque le panneau.
panel-todos = { $chord } plan complet
# Ce que la liste `?` dit de la touche qui affiche le plan en entier, après la touche.
shortcut-todos = afficher le plan en entier
# Ce que /todos met dans la transcription au-dessus du plan qu'il affiche, et ce qu'il dit quand il n'y en a pas.
todos-heading = plan : { $done } sur { $total } terminées
# La même, quand certaines de ses tâches ont été annulées, ce qu'elle compte à part de celles qui sont terminées.
todos-heading-cancelled = plan : { $done } sur { $total } terminées, annulées : { $cancelled }
todos-none = cette session n'a pas encore de plan
# Ce que /issues et /prs mettent dans la transcription au-dessus de la liste, et l'unique ligne qu'ils disent quand la session n'a rien nommé.
references-heading-issues = { $count ->
    [one] { $count } ticket nommé dans cette session :
   *[other] { $count } tickets nommés dans cette session :
    }
references-heading-prs = { $count ->
    [one] { $count } pull request nommée dans cette session :
   *[other] { $count } pull requests nommées dans cette session :
    }
references-none-issues = Aucun ticket n'a encore été nommé dans cette session.
references-none-prs = Aucune pull request n'a encore été nommée dans cette session.
# L'état que porte chaque tâche d'un plan affiché, à côté de sa marque.
todos-status-pending = à faire
todos-status-active = en cours
todos-status-waiting = en attente
todos-status-done = terminée
todos-status-cancelled = annulée

# L'état « fichiers » du panneau d'informations, qui liste ce que la session a écrit (`/diff`).
# Son titre, au-dessus de la liste : combien de fichiers les appels d'écriture de la session ont modifiés.
files-heading = { $count ->
    [one] { $count } fichier modifié
   *[other] { $count } fichiers modifiés
    }
# Le contrôle à l'extrémité droite de ce titre, qui met fin à l'état.
files-close = x
# À côté de ce titre après une reprise, puisque l'enregistrement de la session ne garde aucune modification.
files-earlier-not-kept = les modifications antérieures ne sont pas conservées
# La première et la dernière ligne d'une liste plus longue que sa place, avec les fichiers omis.
files-more-above = ↑ { $count } de plus au-dessus
files-more-below = ↓ { $count } de plus en dessous
# La dernière ligne de cette liste quand des fichiers sont arrivés depuis la dernière touche.
files-more-below-new = ↓ { $count } de plus en dessous, dont { $new } nouveaux
# La ligne au-dessus des modifications quand certaines de leurs lignes ont défilé hors de vue en haut,
# et la ligne en dessous pour celles qui sont hors de vue en bas.
files-rows-above = { $count ->
    [one] ↑ { $count } ligne au-dessus
   *[other] ↑ { $count } lignes au-dessus
    }
files-rows-below = { $count ->
    [one] ↓ { $count } ligne en dessous
   *[other] ↓ { $count } lignes en dessous
    }
# Au-dessus de chaque modification du fichier sélectionné : sa place parmi elles et le tour où elle a été faite.
files-edit-header = modification { $index } sur { $total }, tour { $turn }
# La barre au-dessus des modifications : le contrôle de la modification qui précède celle du haut, la
# place de celle-ci parmi les autres, et le contrôle de la modification qui la suit.
files-previous-edit = ← précédente
files-edit-position = modification { $index } sur { $total }
files-next-edit = suivante →
# Après le nom du fichier sélectionné.
files-edit-count = { $count ->
    [one] { $count } modification
   *[other] { $count } modifications
    }
# Laissé dans la transcription par /diff avant que la session n'ait écrit un fichier.
files-nothing-written = aucun fichier n'a encore été écrit dans cette session
# Laissé dans la transcription par /diff sur un terminal trop étroit pour cet état.
files-too-narrow = La vue des fichiers demande un terminal d'au moins { $columns } colonnes de large.
# La dernière ligne du panneau tant que l'état est ouvert, avec ses touches, et celle de la
# ligne d'aide là où le panneau n'est pas dessiné.
files-keys = ↑↓ fichier  ←→ modification  PgUp PgDn défiler  q retour
# La section Fichiers du panneau d'informations : son titre, et combien de fichiers la session a écrits.
panel-files = Fichiers
panel-files-total = { $count ->
    [one] { $count } fichier
   *[other] { $count } fichiers
    }

# Dit d'un fichier d'instructions permanentes assez long pour mériter une mention, et qui part avec
# chaque requête de la session. La source est son chemin relatif à l'espace de travail, ou
# ~/.bravebot/AGENTS.md, et reste telle quelle ; les tailles sont des nombres d'octets. Le fichier a
# tout de même été chargé.
source-is-large = { $source } fait { $bytes } octets, et chaque requête que cette session envoie le porte
# Dit une fois pour le tour, de tous les fichiers d'instructions ensemble plutôt que d'un seul.
sources-large-together = les instructions permanentes font { $bytes } octets en tout, au-delà de { $limit }, et chaque requête que cette session envoie les porte
# Un fichier de règle, gardé dans .bravebot/rules ou ~/.bravebot/rules, qui a été ajouté aux
# instructions parce qu'un fichier utilisé par la session correspond à l'un de ses chemins. La règle
# est son emplacement et reste telle quelle ; le fichier est le nom que le planificateur ou la
# personne a saisi, affiché de façon qu'aucun caractère ne soit caché.
rule-loaded = { $rule } a été ajouté aux instructions : { $file } correspond à ses chemins
# Les fichiers de règle du projet qui n'ont pas été lus, parce que le répertoire n'est pas approuvé.
# Un nombre et aucun nom : un nom dans un répertoire que personne n'a approuvé n'est pas montré.
rules-directory-not-trusted =
    { $count ->
        [one] 1 fichier de règle de .bravebot/rules n'a pas été chargé : ce répertoire n'est pas approuvé
       *[other] { $count } fichiers de règle de .bravebot/rules n'ont pas été chargés : ce répertoire n'est pas approuvé
    }
# Des fichiers d'un répertoire de règles (.bravebot/rules ou ~/.bravebot/rules) qui ne sont pas des
# règles, parce que leurs noms ne sont pas du texte et ne peuvent donc être ni comparés ni montrés.
# Le répertoire reste tel quel.
rule-names-not-text =
    { $count ->
        [one] 1 fichier de { $directory } n'a pas été lu comme une règle : son nom n'est pas du texte
       *[other] { $count } fichiers de { $directory } n'ont pas été lus comme des règles : leurs noms ne sont pas du texte
    }
# Un fichier de règle qui ouvre un bloc de frontmatter sans jamais le fermer, ou une liste paths avec
# un [ et sans ] fermant, ou une valeur paths qui n'est pas une liste de motifs glob. Écarté plutôt
# que lu comme du texte à chaque tour, puisque le fichier devait se limiter à certains chemins et
# qu'ils ne peuvent pas être lus.
rule-frontmatter-unreadable = { $rule } n'a pas été chargé : son frontmatter ou ses chemins n'ont pas pu être lus, donc il peut manquer un --- ou un ], ou paths n'est pas une liste
# Les fichiers de règle du ~/.bravebot/rules de la personne qui n'ont pas été chargés, parce que le
# chemin vers le fichier passe par le répertoire de travail ou par un répertoire ouvert à côté, où un
# tour peut écrire.
home-rules-reached-through-the-workspace =
    { $count ->
        [one] 1 fichier de règle de ~/.bravebot/rules n'a pas été chargé : le chemin qui y mène passe par un répertoire où cette session peut écrire
       *[other] { $count } fichiers de règle de ~/.bravebot/rules n'ont pas été chargés : le chemin qui y mène passe par un répertoire où cette session peut écrire
    }
# Vérifications indicatives affichées uniquement dans un dépôt de sources de Bravebot.
doctor-development = environnement de développement { $path }
doctor-agents-ok = OK (lien vers agents/AGENTS.md)
doctor-agents-copy-ok = OK (copie Windows de agents/AGENTS.md)
doctor-agents-missing = absent ; lancez `python3 agents/setup.py link` à la racine du dépôt
doctor-agents-broken = lien rompu ou illisible ; lancez `python3 agents/setup.py link` à la racine du dépôt
doctor-agents-wrong = le lien pointe vers la mauvaise cible ; lancez `python3 agents/setup.py link` à la racine du dépôt
doctor-agents-copy-stale = copie Windows obsolète ou illisible ; lancez `python3 agents/setup.py link` à la racine du dépôt
doctor-agents-conflict = conflit : résolvez d'abord le fichier ou le répertoire existant, puis lancez `python3 agents/setup.py link` à la racine du dépôt
doctor-agents-unreadable = impossible d'inspecter ce chemin ; résolvez d'abord ses permissions d'accès
doctor-direnv-ok = disponible dans le PATH
doctor-direnv-missing = introuvable dans le PATH ; consultez https://direnv.net/ ou lancez `brew install direnv`

status-undecided = non décidé
sessions-usage = sessions accepte --json et --cwd suivi d'un répertoire, stop, rm, delete et l'identifiant d'une session, purge, list, import et le nom d'un outil, ou search et un texte
sessions-none = Aucune session en arrière-plan.
sessions-no-home = Il n'y a pas de répertoire d'état où chercher des sessions en arrière-plan.
sessions-missing = Aucune session en arrière-plan { $id }.
sessions-ambiguous = Plusieurs sessions en arrière-plan commencent par { $id }.
sessions-stopped = { $name } est arrêtée.
sessions-not-running = { $name } n'était pas en cours d'exécution.
sessions-stop-failed = Impossible d'enregistrer l'arrêt : { $problem }
sessions-removed = { $name } a été supprimée.
sessions-remove-running = { $name } est en cours d'exécution. Arrêtez-la avec : bravebot sessions stop { $id }
sessions-remove-failed = Impossible de supprimer la session : { $problem }
sessions-import-usage = sessions import accepte claude-code ou opencode, puis --project <répertoire> s'il ne s'agit pas de celui-ci, puis --all ou les premiers caractères de chaque session à copier
sessions-import-unknown-layout = { $path } ne contient pas les sessions d'opencode dans un format que cette version lit, donc rien n'a été copié.
sessions-import-unreadable = Impossible de lire { $path } : { $problem }
sessions-import-no-project = { $path } n'est pas un répertoire.
sessions-import-no-source = Il n'y a pas de répertoire de profil où chercher les sessions de { $tool }.
sessions-import-none = { $tool } n'a gardé aucune session à copier pour { $directory }.
sessions-import-row = { $id }  { $when }  { $title }
sessions-import-row-there = { $id }  { $when }  { $title }  (déjà copiée)
sessions-import-how = Nommez celles à copier par leurs premiers caractères, ou passez --all.
sessions-import-copied = « { $title } » copiée sous { $id }. Reprenez-la avec : bravebot --resume { $id }
sessions-import-there = « { $title } » est déjà ici, et a été laissée telle quelle.
sessions-import-missing = Aucune session { $tool } ici ne commence par { $id }.
sessions-import-ambiguous = Plusieurs sessions { $tool } ici commencent par { $id }.
sessions-import-failed = Impossible d'écrire « { $title } » : { $problem }
sessions-search-usage = sessions search accepte le texte à trouver, et peut y ajouter since:<n>h, since:<n>d ou since:<n>w, et workspace:<répertoire> s'il ne s'agit pas de celui-ci
sessions-search-none = Aucune session ne correspond.
sessions-list-usage = sessions list accepte --json, et --limit avec un nombre
sessions-list-none = Aucune session n'est enregistrée pour ce répertoire.
sessions-list-row = { $id }  { $when }  { $title }  { $branch }  { $front }  { $state }
sessions-list-continuable = peut être reprise
sessions-list-not-continuable = ne peut pas être reprise
sessions-list-unknown = inconnu
sessions-list-more = { $held } de plus. Passez --limit pour les voir.
sessions-delete-usage = sessions delete accepte l'identifiant d'une session, et sessions purge accepte --dry-run et -y
sessions-delete-invalid = { $id } n'a pas la forme d'un identifiant de session.
sessions-delete-missing = Aucune session { $id } n'est enregistrée pour ce répertoire.
sessions-delete-held = La session { $id } s'exécute en arrière-plan. Arrêtez-la d'abord avec : bravebot sessions stop { $id }
sessions-delete-failed = Impossible de supprimer la session { $id }.
sessions-delete-done = Session { $id } supprimée.
sessions-purge-none = Aucune session n'est enregistrée pour ce répertoire.
sessions-purge-row = supprimerait { $id }  { $when }  { $title }
sessions-purge-held = { $id } laissée, car elle s'exécute en arrière-plan
sessions-purge-question = Supprimer les sessions enregistrées pour { $directory }, { $count } au total, avec leurs journaux d'audit et leurs index de recherche ?
sessions-purge-needs-yes = sessions purge demande avant de supprimer, et il n'y a pas de terminal où demander. Passez -y pour supprimer sans demander, ou --dry-run pour voir ce qu'il supprimerait.
sessions-purge-declined = Rien n'a été supprimé.
sessions-purge-done = Supprimées : { $count }.
# Ce que dit `bravebot stats`. Les chiffres sont des nombres que le programme a notés, donc les seuls
# mots ici sont les titres et la phrase qui dit ce que les chiffres couvrent.
stats-usage = stats accepte --days avec un nombre de jours, --models, et --project avec un répertoire s'il ne s'agit pas de celui-ci
stats-scope-everything = Toutes les sessions enregistrées, dans tous les projets
stats-scope-days = { $days ->
    [one] Sessions dont la dernière écriture date du dernier jour, dans tous les projets
   *[other] Sessions dont la dernière écriture date des { $days } derniers jours, dans tous les projets
    }
stats-scope-project = Toutes les sessions enregistrées dans { $project }
stats-scope-days-project = { $days ->
    [one] Sessions dont la dernière écriture date du dernier jour, dans { $project }
   *[other] Sessions dont la dernière écriture date des { $days } derniers jours, dans { $project }
    }
stats-column-model = Modèle
stats-column-sessions = Sessions
stats-column-turns = Tours
stats-column-tokens = Jetons
stats-column-read = Lus
stats-column-written = Écrits
# Les jetons qu'un enregistrement contient et que sa répartition entre lus et écrits ne couvre pas :
# chaque jeton d'une session écrite avant que cette répartition soit conservée.
stats-column-unsplit = Non répartis
# Les jetons que le service a servis depuis son cache et ceux qu'il y a écrits, additionnés sur les
# sessions dont l'enregistrement porte ces chiffres.
stats-column-cache-read = Lus en cache
stats-column-cache-written = Écrits en cache
# Lus en cache sur les jetons lus par les sessions dont l'enregistrement porte les chiffres du
# cache, en pourcentage, ou un tiret quand ces sessions n'ont rien lu.
stats-column-hit-rate = Taux de succès
# Un taux sous cet en-tête. Le français sépare le nombre du signe pour cent.
stats-hit-rate = { $rate } %
# Le service qui a répondu aux sessions d'une ligne, un mot fixe par sorte de service.
stats-column-service = Service
stats-service-aichat = brave
stats-service-bedrock = bedrock
stats-service-gateway = passerelle
stats-service-chatgpt = chatgpt
stats-service-xai = xai
# Une session dont l'enregistrement ne nomme aucun service : une session écrite avant que le service
# soit conservé.
stats-service-unknown = inconnu
# Combien de sessions ne portent aucun chiffre de cache, et que le taux de succès laisse donc de
# côté ; combien d'entre elles ont tourné sur un service qui n'en indique aucun ; et combien ne
# nomment aucun service.
stats-without-cache = { $count ->
    [one] 1 session ne porte aucun chiffre de cache et n'entre pas dans le taux de succès. Sur un service qui n'en indique aucun : { $silent }. Sans service nommé, donc peut-être antérieures aux chiffres du cache : { $older }.
   *[other] { $count } sessions ne portent aucun chiffre de cache et n'entrent pas dans le taux de succès. Sur un service qui n'en indique aucun : { $silent }. Sans service nommé, donc peut-être antérieures aux chiffres du cache : { $older }.
    }
stats-row-total = Total
# Une session dont l'enregistrement ne nomme aucun modèle : une session écrite avant que le modèle
# soit conservé, une dont les tours n'ont jamais atteint un serveur, et une copiée depuis un autre
# programme.
stats-model-unknown = inconnu
stats-incognito = Une session incognito ne laisse aucun enregistrement, donc aucune n'est comptée.
stats-unreadable = { $count ->
    [one] 1 entrée du répertoire des sessions n'a pas pu être lue comme un enregistrement et n'est pas comptée.
   *[other] { $count } entrées du répertoire des sessions n'ont pas pu être lues comme des enregistrements et ne sont pas comptées.
    }
sessions-state-working = au travail
sessions-state-idle = inactive
sessions-state-stopped = arrêtée
sessions-state-interrupted = interrompue
sessions-state-needs-input = attend une réponse ({ $kind })
sessions-state-needs-input-unnamed = attend une réponse
sessions-held-write = écriture
sessions-held-run = exécution
sessions-held-read = lecture
sessions-held-fetch = récupération
sessions-held-server = serveur
sessions-held-vouch = approbation
sessions-held-tools = outils
sessions-held-move = déplacement
sessions-held-manifest = manifeste
sessions-held-question = question
sessions-held-message = message
sessions-view-title = Sessions en arrière-plan
sessions-view-keys = ↑↓ choisir  ·  Entrée rejoindre  ·  Échap quitter
sessions-view-failed = Impossible d'afficher la liste des sessions en arrière-plan : { $problem }
bg-needs-a-prompt = --bg exige l'invite par laquelle commencer
bg-needs-a-terminal = --bg démarre une session depuis un terminal, et ceci n'en est pas un
bg-takes-nothing-else = --bg accepte --model et --effort avant son invite et aucune autre option, et { $flag } ne peut pas atteindre la session qu'il démarre
bg-bypass-refused = --dangerously-skip-permissions est refusé pour une session en arrière-plan, car une session que personne ne surveille ne tourne pas dans un mode qui répond à toutes les questions. Utilisez une exécution unique (-p) pour le demander.
# Dit à qui est attaché, le mode étant fixé tant que le processus tourne (BG-8).
bg-mode = Mode : { $mode }. Il le reste tant que la session tourne ; s'attacher ne peut pas le changer.
bg-not-started = La session en arrière-plan n'a pas démarré.
bg-started = { $id } est démarrée. Rejoignez-la avec : bravebot attach { $id }
bg-spawn-failed = Impossible de démarrer la session en arrière-plan : { $problem }
bg-unsupported = Les sessions en arrière-plan ne sont pas disponibles sur cette plateforme.
bg-handed-over = Session confiée à un processus en arrière-plan. Rejoignez-la avec : bravebot attach { $id }
attach-usage = attach exige l'identifiant d'une session
attach-needs-a-terminal = attach répond aux questions d'une session avec les lignes tapées, et ceci n'est pas un terminal
reply-usage = reply exige l'identifiant d'une session et l'invite à envoyer
attach-not-running = { $name } n'est pas en cours d'exécution.
attach-not-answered = { $name } n'a pas répondu à temps à la demande d'attachement.
attach-unreachable = Impossible de joindre { $name } : { $problem }
attach-taken = Un terminal est déjà attaché à { $name }.
attach-joined = Attaché à { $name }. /detach ou Ctrl-C la laisse en cours d'exécution.
attach-line-not-sent = Non envoyée : la session n'attend pas de ligne.
attach-left = La session est terminée.
attach-detached = Détaché de { $name }. Elle reste en cours d'exécution.
attach-stopping = { $name } s'arrête après une heure d'inactivité. Rejoignez-la de nouveau pour la démarrer.
reply-sent = Envoyée à { $name }.
reply-working = { $name } travaille et n'accepte pas d'invite maintenant. Répondez quand elle est inactive.
reply-needs-input = { $name } attend la réponse à une question. Répondez-y avec : bravebot attach { $id }
reply-not-sent = { $name } n'a pas pris l'invite.
reply-not-answered = { $name } n'a pas répondu à temps à l'invite.
reply-unreachable = Impossible de joindre { $name } : { $problem }
reply-stopping = { $name } s'arrête après une heure d'inactivité. Répondez de nouveau pour la démarrer.
bg-restart-needs-a-terminal = { $name } est arrêtée, et seul un terminal peut la redémarrer.
bg-interrupted-needs-a-terminal = { $name } a été interrompue, et seul un terminal peut la redémarrer.
bg-interrupted-not-repeated = { $name } a été interrompue au milieu d'un tour. La redémarrer ne répète pas ce tour.
resume-held-by-background = { $name } est tenue par une session en arrière-plan en cours d'exécution. Rejoignez-la avec : bravebot attach { $id }
resume-held-by-another-process = { $id } est ouverte dans un autre terminal ou une autre fenêtre, elle ne peut donc pas être reprise ici. Copiez-la avec : bravebot --fork { $id }
resume-changed-while-opening = { $id } a été écrite par un autre processus pendant son ouverture. Reprenez-la.

# `bravebot doctor --sandbox-check` : git, gh, make, cargo et les autres programmes courants, lancés
# comme une session les lance. Une ligne est un flux de travail ; une ligne en échec dit où, quoi
# faire, et où est allée la sortie du programme. La sortie elle-même n'est jamais affichée.
cli-doctor-sandbox-takes-nothing-else = doctor --sandbox-check n'accepte aucun autre argument.
doctor-sandbox-not-here = doctor --sandbox-check exécute des programmes dans le bac à sable sous Linux et macOS. Cette plateforme confine les programmes autrement, et les flux de travail n'y sont pas exécutés.
doctor-sandbox-cannot-confine = Cette machine ne peut pas confiner un programme, il n'y a donc rien à vérifier. bravebot doctor indique le confinement qu'il peut appliquer.
doctor-sandbox-no-place = Il n'y a pas de répertoire d'état où exécuter les flux de travail. bravebot doctor indique quelles variables en nomment un.
doctor-sandbox-temporary = Le répertoire d'état { $path } est le répertoire temporaire, se trouve sous lui ou le contient. Le bac à sable laisse tout programme écrire dans le répertoire temporaire, si bien qu'une écriture refusée n'y pourrait pas être distinguée d'une écriture permise. Déplacez le répertoire d'état ou le répertoire temporaire.
doctor-sandbox-io = Impossible de préparer { $path } : { $detail }
doctor-sandbox-passed = réussi
doctor-sandbox-failed = ÉCHEC
doctor-sandbox-skipped = ignoré
doctor-sandbox-because = car
doctor-sandbox-not-installed = { $programs } n'est pas installé
doctor-sandbox-at = où
doctor-sandbox-exited = étape { $stage }, { $program }, s'est terminé avec le code { $code }
doctor-sandbox-did-not-exit = étape { $stage }, { $program }, ne s'est pas terminé
doctor-sandbox-fix = à faire
doctor-sandbox-fix-refused = Le bac à sable a refusé quelque chose dont ce programme a besoin. Lisez le journal pour trouver le chemin, puis ajoutez le répertoire avec --add-dir ou /add-dir, ou exécutez vous-même la commande hors d'une session.
doctor-sandbox-fix-allowed = Le bac à sable a laissé un programme atteindre une chose qu'il sert justement à lui interdire. Ne vous y fiez pas avant que ce soit corrigé, et signalez-le.
doctor-sandbox-fix-without = Le flux de travail échoue aussi sans le bac à sable, qui n'en est donc pas la cause. Vérifiez que le programme fonctionne sur cette machine.
doctor-sandbox-fix-setup = La préparation du flux de travail a échoué hors du bac à sable. Vérifiez que le programme fonctionne sur cette machine.
doctor-sandbox-fix-not-confined = La plateforme n'a pas voulu confiner le programme : { $detail }
doctor-sandbox-fix-login = gh a une connexion hors du bac à sable qu'il ne peut pas lire dans celui-ci. Elle est peut-être conservée dans un fichier que le bac à sable refuse, comme un trousseau autre que le trousseau « session ». Ajoutez ce fichier à sandbox.filesystem.allowRead dans vos réglages, ou rangez le jeton dans un fichier que le bac à sable laisse lire à un programme avec : gh auth login --insecure-storage
doctor-sandbox-log = journal
doctor-sandbox-total = total
doctor-sandbox-counts = réussis : { $passed }, en échec : { $failed }, ignorés : { $skipped }

handoff-needs-a-goal = /handoff prend la suite du travail, pour laquelle le résumé est écrit
handoff-nothing-to-hand-off = rien à transmettre pour l'instant : la session n'a pas d'enregistrement avant la fin de son premier tour
handoff-ready = le résumé est dans la zone de saisie. Modifiez-le, puis Entrée démarre une nouvelle session à partir de lui, ou Échap l'abandonne. Les décisions sur les fichiers et les autorisations données ici ne sont pas reprises
handoff-untrusted = le résumé n'a pas été proposé : cette conversation a rencontré du contenu non fiable, donc la nouvelle session ne partirait pas de ce que le planificateur aurait pu retenir
handoff-failed = le résumé n'a pas pu être écrit : { $problem }
handoff-stopped = la rédaction du résumé a été arrêtée
commit-message-usage = /commit-message prend --staged ou --range <a>..<b>, puis des mots sur le format voulu
commit-message-nothing = rien à rédiger : les changements désignés ne montrent aucun fichier
commit-message-credential = les changements contiennent ce qui ressemble à un identifiant secret, donc aucune partie n'a été envoyée à un modèle
commit-message-none-written = le modèle n'a pas indiqué où commence le message, donc il n'y a pas de brouillon
commit-message-ready = le brouillon est dans la zone de saisie. Modifiez-le, puis Entrée l'envoie au planificateur comme votre invite, ou Échap l'abandonne. Le planificateur n'a pas vu le diff
commit-message-partial = les changements dépassaient ce qu'une lecture prend, donc le brouillon décrit la partie lue
commit-message-failed = le message de commit n'a pas pu être rédigé : { $problem }
commit-message-stopped = la rédaction du message de commit a été arrêtée
commit-message-untrusted = aucun brouillon n'a été rédigé : le diff touchait un chemin que personne n'a approuvé, donc il n'a pas été envoyé à un modèle
handoff-started = transmis : ceci est une nouvelle session, et la précédente est restée telle quelle. Pour y revenir, lancez `bravebot --resume { $id }`

enhance-ready = la ligne améliorée est dans la zone de saisie. Modifiez-la, puis Entrée l'envoie, ou Échap remet ce que vous aviez écrit
enhance-ready-vi = la ligne améliorée est dans la zone de saisie. Modifiez-la, puis Entrée l'envoie, ou Ctrl-C remet ce que vous aviez écrit
enhance-invisible-removed = { $count ->
    [one] { $count } caractère invisible a été retiré de la ligne améliorée
   *[other] { $count } caractères invisibles ont été retirés de la ligne améliorée
    }
enhance-untrusted = l'amélioration n'a pas été proposée : cette conversation a rencontré du contenu non fiable, donc la réécriture ne serait pas faite de mots que le planificateur aurait pu retenir
enhance-unusable = l'amélioration n'a pas été proposée : elle est revenue vide ou de plus de { $limit } caractères
enhance-line-changed = l'amélioration n'a pas été proposée : la ligne a changé pendant son écriture
enhance-failed = la ligne n'a pas pu être améliorée : { $problem }
enhance-stopped = l'amélioration a été arrêtée
enhance-not-a-command = { $key } réécrit une invite, et une ligne qui commence par / est une commande ou une compétence, donc elle a été laissée telle quelle
enhance-not-with-a-picture = { $key } réécrit des mots, et cette ligne contient une image ou un fichier déposé, donc elle a été laissée telle quelle
enhance-too-long = { $key } réécrit une ligne de { $limit } caractères au plus, et celle-ci est plus longue, donc elle a été laissée telle quelle

# /sandbox. Le mode est le choix d'une personne, et les phrases disent ce qu'il change et à partir de quand.
session-sandbox-report = mode du bac à sable : { $detail }
session-sandbox-from-command = { $mode } depuis /sandbox
session-sandbox-from-flag = { $mode } depuis --sandbox
session-sandbox-needs-a-mode = /sandbox demande l'un de : { $names }, ou rien pour afficher le mode en vigueur
session-sandbox-already = Le mode du bac à sable est déjà { $mode }.
session-sandbox-set = Le mode du bac à sable est { $mode } pour le reste de cette session.
session-sandbox-turn-follows-it = Le tour en cours l'utilise pour chaque programme qu'il lance à partir de maintenant. Un programme déjà lancé garde son profil.
session-sandbox-set-off = Le mode du bac à sable est off pour le reste de cette session : les programmes que `run` lance n'ont aucun profil.
session-sandbox-jobs-keep-their-mode = Les tâches d'arrière-plan encore en cours gardent le mode avec lequel elles ont démarré et peuvent encore écrire dans le projet : { $jobs }. /jobs stop <nom> en termine une.
session-sandbox-refused-mode =
    /sandbox { $asked } est refusé : { $pinned_in } fixe sandbox.mode à { $pinned }, et une session ne peut
    lire ni écrire davantage. { $looser }
session-sandbox-refused-network =
    /sandbox { $asked } est refusé : { $pinned_in } fixe run.network à closed, et un programme lancé sans
    bac à sable n'y est pas tenu. Utilisez /sandbox workspace-write, read-only ou strict.
cli-usage-doctor-push-identity = Demander à GitHub sous quel compte chacune de vos clés ssh pousse
cli-doctor-push-identity-argument = doctor --push-identity accepte au plus un argument, écrit <hôte>/<propriétaire>.
doctor-push-no-home = Il n'y a pas de répertoire personnel où chercher des clés ssh.
doctor-push-no-keys = Aucun fichier de clé publique n'a été trouvé aux noms par défaut de ssh ni dans une ligne IdentityFile de ~/.ssh/config, il n'y a donc aucune clé à interroger.
doctor-push-remote = Dépôt distant
doctor-push-no-remote = aucun propriétaire nommé, aucun identifiant ne peut donc lui être comparé ; passez <hôte>/<propriétaire> ou lancez la commande dans un dépôt dont origin est une adresse ssh sur { $host }
doctor-push-no-fingerprint = empreinte illisible
doctor-push-login = enregistrée pour { $login }
doctor-push-login-owns = enregistrée pour { $login }, qui possède { $owner }
doctor-push-login-differs = enregistrée pour { $login }, qui n'est pas { $owner } (il peut tout de même y écrire comme membre d'une organisation ou comme collaborateur)
doctor-push-not-recognised = aucun compte sur { $host } n'a cette clé (Permission denied (publickey))
doctor-push-unanswered = { $host } n'a donné aucune réponse pour cette clé
doctor-push-chosen = Choisie
doctor-push-chosen-by = git.identities nomme cette clé pour le propriétaire
doctor-push-chosen-at-prompt = vous avez choisi cette clé pour le propriétaire à une demande d'exécution ; /reach keys dans le client en terminal la liste et l'oublie

## L'invite qui propose un plan terminé en mode plan
agent-plan-approval-header = Plan
agent-plan-approval-accept-edits = Oui, accepter les modifications
agent-plan-approval-accept-edits-detail = Quitter le mode plan et exécuter le plan. Les écritures passent sans demander ; les commandes sont toujours demandées.
agent-plan-approval-ask = Oui, demander avant chaque modification
agent-plan-approval-ask-detail = Quitter le mode plan et exécuter le plan, en demandant avant chaque écriture et chaque commande.
agent-plan-approval-auto = Oui, et utiliser le mode automatique
agent-plan-approval-auto-detail = Quitter le mode plan et exécuter le plan. Un modèle répond aux questions sur les commandes et les téléchargements qu'il peut traiter. Les écritures passent sans demander.
agent-plan-approval-keep-planning = Non, continuer à planifier
## La question qui demande d'accepter un producteur et son relecteur avant le début de certaines tâches d'un tableau d'équipe
agent-team-acceptance-header = Tableau d'équipe
agent-team-acceptance-prompt = La tâche { $producer } (tentative { $producer_attempt }, rapport étiqueté { $producer_label }) a produit un travail, et la tâche { $reviewer } (tentative { $reviewer_attempt }, rapport étiqueté { $reviewer_label }) l'a relu. Si vous acceptez ce travail, ces tâches démarrent : { $protected }. Aucun rapport, ni aucune affirmation d'approbation qu'il contient, ne les démarre ; seule votre réponse le fait.
agent-team-acceptance-accept = Accepter ce travail
agent-team-acceptance-accept-detail = Démarrer les tâches retenues qui n'ont pas d'autre dépendance non terminée. Cela ne couvre que ces deux tentatives ; si l'une des tâches s'exécute de nouveau, la question est reposée.
agent-team-acceptance-decline = Ne pas accepter
agent-team-acceptance-decline-detail = Laisser les tâches retenues en attente.
# Ce qu'est le gestionnaire d'un lien bravebot:// dans la table d'usage.
cli-usage-handle-uri = Ouvrir une session depuis un lien bravebot://open, son invite placée dans la zone de saisie sans être envoyée
# Dit quand --handle-uri reçoit autre chose que le lien seul, ou une option qui changerait le
# fonctionnement de la session. Un lien porte un répertoire et des mots, rien d'autre.
deep-link-takes-one-link = --handle-uri prend un lien bravebot://open et rien d'autre
# Dit quand le réglage deepLinks vaut false.
deep-link-switched-off = Les liens qui ouvrent une session sont désactivés par le réglage deepLinks
# Dit quand un lien est lu dans un programme sans terminal où ouvrir la session.
deep-link-needs-a-terminal = Un lien ouvre une session dans un terminal, et ce programme n'en a pas
# Les façons dont un lien est refusé. Aucune ne cite le lien : son texte est celui d'un autre.
deep-link-not-a-link = Ce n'est pas un lien bravebot://open
deep-link-too-long = Ce lien dépasse les { $limit } octets lus
deep-link-parameter = Un lien peut porter dir et prompt, chacun une fois, et rien d'autre
deep-link-encoding = Le texte de ce lien n'est pas de l'UTF-8 encodé en pourcentage valide
deep-link-directory = Le dir du lien n'est pas un chemin absolu
# Un dir qui est un partage sur une autre machine ou un chemin de périphérique. Il n'est pas ouvert,
# car l'ouvrir sous Windows se connecte à la machine qu'il désigne.
deep-link-network-path = Le dir du lien est un chemin réseau ou de périphérique, qu'un lien ne peut pas ouvrir
# La première ligne d'une session qu'un lien a démarrée dans le répertoire personnel à cause de ce
# qu'il désignait. Le chemin est celui du lien et arrive échappé.
deep-link-started-in-home = Le lien désignait { $dir }, qui n'est pas un répertoire auquel vous avez accordé votre confiance ici, donc cette session a démarré dans votre répertoire personnel
# Sous la zone de saisie tant que les mots qu'un lien extérieur y a mis s'y trouvent encore.
deep-link-banner = Invite d'un lien externe, pas encore envoyée  ·  lisez-la, puis Entrée l'envoie
deep-link-banner-long = Invite d'un lien externe, { $count } caractères, non envoyée  ·  faites défiler et relisez tout d'abord
deep-link-banner-unshown = Lien externe, { $count } caractères, pas tout vu  ·  Entrée montre la suite
deep-link-blank-lines-removed = { $count ->
    [one] { $count } ligne vide retirée de l'invite de ce lien
   *[other] { $count } lignes vides retirées de l'invite de ce lien
    }

## Un modèle que le compte ChatGPT ne propose pas

# Dit lorsque l'hôte de service refuse le modèle d'un tour parce que le compte ne le propose pas
# (CHATGPT-8). La première phrase est celle du terminal et de l'exécution en une passe, en minuscules
# avec une seconde phrase pour le remède, et la seconde est celle de la fenêtre, une phrase avec une
# majuscule. Aucune ne nomme le modèle ni ne cite le service, et aucune n'envoie la personne se
# reconnecter : le refus porte sur le modèle.
failure-account-model-not-offered = OpenAI ne propose pas ce modèle à ce compte ChatGPT. Choisissez un autre modèle
desktop-chatgpt-model-not-offered = OpenAI ne propose pas ce modèle à ce compte ChatGPT, donc choisissez un autre modèle.

# Ce que dit le pointeur sur une cible de ce que fait un clic dessus, sur la ligne des raccourcis, dans la
# place qu'ils laissent. Chacun tient en une ligne, dans la voix de l'interface, et aucun ne reprend
# un mot du texte sous la cible. L'adresse ou le chemin d'un lien le suit sur la même ligne s'il y a
# de la place.
hover-back = cliquer pour quitter cette vue
hover-reply = cliquer pour copier cette réponse
hover-block = cliquer pour copier ce bloc
hover-queued = cliquer pour reprendre cette invite dans la zone de saisie
hover-queued-command = cliquer pour retirer cette commande de la file
hover-queued-remove = cliquer pour retirer ceci de la file
hover-queued-clear = cliquer pour retirer tout ce qui attend
hover-call-toggle = cliquer pour déplier ou replier cet appel
hover-call-open = cliquer pour ouvrir le défilement sur cet appel
hover-delegate = cliquer pour ouvrir la vue de ce délégué
hover-address = ctrl-clic pour ouvrir cette adresse dans le navigateur
hover-path = cliquer pour afficher ce fichier, ctrl-clic pour l'ouvrir dans l'éditeur
hover-path-edit = ctrl-clic pour ouvrir ce fichier dans l'éditeur
hover-panel-model = cliquer pour choisir le modèle
hover-panel-effort = cliquer pour choisir l'effort
hover-panel-context = cliquer pour voir à quel point le contexte est plein
hover-panel-servers = cliquer pour lister les serveurs MCP
hover-panel-languages = cliquer pour lister les serveurs de langage
hover-panel-hide = cliquer pour masquer le panneau
hover-panel-files = cliquer pour voir les fichiers que cette session a modifiés
hover-panel-file = cliquer pour voir les modifications de ce fichier
hover-panel-close-files = cliquer pour revenir au panneau
hover-panel-edit-previous = cliquer pour aller à la modification précédente
hover-panel-edit-next = cliquer pour aller à la modification suivante
hover-panel-name = cliquer pour renommer cette session
hover-panel-task = cliquer pour aller au tour qui a écrit cette tâche
hover-panel-task-delegate = cliquer pour aller au tour qui a écrit cette tâche, ctrl-clic pour ouvrir la vue de son délégué
hover-panel-detail = cliquer pour ouvrir ou fermer le texte de cette tâche
hover-panel-link = cliquer pour ouvrir cette adresse dans le navigateur
hover-footer-mode = cliquer pour changer le mode de permission
hover-footer-trail = cliquer pour afficher ou masquer la trace
hover-footer-shortcuts = cliquer pour afficher ou masquer les touches
hover-footer-info = cliquer pour afficher le panneau d'informations
hover-footer-watch = cliquer pour ouvrir la vue de ce qu'a fait le tour
hover-footer-outputs = cliquer pour ouvrir ce que les commandes ont affiché
hover-footer-background = cliquer pour passer la commande en arrière-plan
hover-footer-held = cliquer pour revenir à la fin
hover-standing = cliquer pour lister ce qui continue
hover-footer-cancel-shell = cliquer pour quitter le mode shell
hover-footer-paste = cliquer pour coller l'image
hover-item = cliquer pour choisir celui-ci, cliquer encore pour le prendre
hover-scrollbar = cliquer pour amener la vue ici, glisser le curseur pour défiler
hover-pinned = cliquer pour aller à cette invite
hover-to-tail = cliquer pour revenir aux dernières lignes
hover-face = cliquer pour le faire cligner des yeux ou regarder ailleurs

# Le petit menu qu'un clic droit ouvre sur une réponse, le bloc d'un délégué ou une sélection tenue.
# Un mot ou une courte expression par entrée, et chacune fait ce que fait la commande ou le clic
# qu'elle représente.
menu-copy = copier
menu-copy-text = copier comme texte
menu-branch = créer une branche de cette session
menu-open-delegate = ouvrir ce délégué

agent-rule-approval-private = Ces mots viennent de contenu privé : ils ne peuvent pas devenir une règle tels quels. Tapez la règle avec vos propres mots pour la garder, ou refusez.

## Ce que chaque catalogue dit de lui-même, dans la liste où on le choisit

locale-name = Français


## La fenêtre de bureau

ui-settings-appearance = Apparence
ui-settings = Réglages
ui-settings-general = Général
ui-settings-general-explained = L'apparence de cette fenêtre et la langue qu'elle utilise
ui-settings-theme = Thème
ui-settings-theme-explained = Système suit le système d'exploitation. Clair et Sombre restent tels quels, quoi qu'il indique.
ui-appearance-system = Système
ui-appearance-light = Clair
ui-appearance-dark = Sombre
ui-settings-language = Langue
ui-settings-display-language = Langue d'affichage
ui-settings-language-explained = Automatique suit la langue de votre fichier de réglages, puis celle du système.
ui-settings-language-automatic = Automatique
ui-settings-language-next-start = S'applique au prochain démarrage de bravebot.
ui-settings-language-overridden = BRAVEBOT_LOCALE est définie : c'est elle qui décide de la langue, quel que soit le choix fait ici.
ui-settings-language-unsaved = Impossible d'enregistrer la langue.
ui-settings-language-unread = Impossible de lire le réglage de langue.
ui-settings-restart = Redémarrer
ui-settings-restart-running = Un tour est encore en cours. Redémarrez une fois qu'il est terminé ou arrêté.
ui-accounts-heading = Comptes
ui-accounts-signed-in = Connecté
ui-accounts-key-stored = Clé enregistrée
ui-accounts-key-from-environment = Clé fournie par l'environnement
ui-accounts-no-key-needed = Aucune clé nécessaire
ui-accounts-not-signed-in = Non connecté
ui-accounts-unusable = Inutilisable
ui-accounts-misconfigured = La configuration est illisible
ui-accounts-with-cli = Avec l'outil en ligne de commande bravebot :
ui-accounts-copy-command = Copier la commande
ui-accounts-sign-out = Se déconnecter
ui-accounts-sign-out-title = Se déconnecter de { $name } ?
ui-accounts-sign-out-body = bravebot oublie cette connexion sur cet ordinateur. Les tours qui l'utilisent s'arrêtent jusqu'à ce que vous vous reconnectiez.
ui-accounts-sign-out-gateway-body = La clé reste valable chez { $host } tant que vous ne l'y révoquez pas.
ui-accounts-signed-out = Déconnecté de { $name }.
ui-accounts-sign-out-failed = Impossible de se déconnecter de { $name }.
ui-accounts-environment-note = Voici les connexions que cette application voit. Une clé définie seulement dans l'environnement d'un terminal n'est pas vue ici.
ui-accounts-unread = L'agent n'a pas listé ses connexions. Recompilez ou réinstallez l'application, puis actualisez.
ui-accounts-sign-in = Se connecter
ui-accounts-waiting = En attente de la fin de votre connexion…
ui-accounts-requesting-code = Demande d'un code…
ui-accounts-port = Port { $port }
ui-accounts-stops-waiting = L'attente s'arrête à { $time }.
ui-accounts-show-sign-in-window = Afficher la fenêtre de connexion
ui-accounts-cancel = Annuler
ui-accounts-cancelled = Connexion annulée.
ui-accounts-signed-in-to = Connecté à { $name }.
ui-accounts-sign-in-failed = Impossible de se connecter à { $name }.
ui-accounts-sign-in-busy = Une autre connexion est déjà en cours.
ui-accounts-setup-heading = Se connecter à un service
ui-accounts-setup-pointer = Connectez-vous à un compte ChatGPT, xAI ou AWS, ou saisissez la clé de Brave Premium, d’OpenRouter ou d’une autre passerelle, sous Comptes, plus haut.
ui-accounts-enter-key = Saisir la clé
ui-accounts-replace-key = Remplacer la clé
ui-accounts-key-window-open = Saisissez la clé dans sa fenêtre.
ui-accounts-show-key-window = Afficher la fenêtre de la clé
ui-accounts-key-stored-for = Clé enregistrée pour { $name }.
ui-accounts-key-not-stored-for = Impossible d'enregistrer la clé pour { $name }.
ui-unconfigured-title = Connecter un service de modèles
ui-unconfigured-subtitle = L'agent n'a encore aucun service de modèles utilisable. Vous pouvez continuer à parcourir les conversations et à rédiger des brouillons.
ui-unconfigured-body = Connectez-vous à un compte, ou configurez une passerelle ou AWS Bedrock, dans les réglages de l'agent.
ui-unconfigured-open-settings = Ouvrir les réglages de l'agent
ui-unconfigured-continue = Continuer la navigation
ui-unconfigured-details = Détails techniques
ui-pick-account-model-title = Choisir un modèle
ui-pick-account-model-use = Utiliser
ui-pick-account-model-not-now = Pas maintenant
ui-pick-account-model-open = Choisir un modèle
ui-pick-account-model-open-hint = Rien de ce qui est configuré ne sert le modèle de cette conversation. Choisissez l'un des modèles de vos comptes.
ui-pick-account-model-none-title = Aucun modèle à choisir
ui-pick-account-model-picked = Cette conversation utilisera { $name }
ui-pick-account-model-picked-hint = Vous pouvez en changer dans le sélecteur de modèle.
ui-usage-ping-notice = Une fois par jour, BraveBot envoie à Brave un signal d'utilisation anonyme avec la version, votre système d'exploitation, la façon dont il a été installé, l'interface et le type de service que vous utilisez, si vous avez premium, et s'il s'agit de votre première utilisation du jour, de la semaine et du mois. Il ne contient jamais vos invites, vos fichiers ni vos clés. Vous pouvez le désactiver dans les réglages, sous Général.
ui-usage-ping-notice-short = Une fois par jour, BraveBot envoie à Brave un signal d'utilisation anonyme. Il ne contient jamais vos invites, vos fichiers ni vos clés.
ui-usage-ping-notice-more = Plus…
ui-usage-ping-notice-less = Moins
ui-usage-ping-notice-settings = Ouvrir les réglages
ui-usage-ping-notice-dismiss = Fermer l'avis sur le signal d'utilisation
ui-crash-reports-notice = Si BraveBot plante, il envoie à Brave un rapport au démarrage suivant. Le rapport contient la version, votre système d'exploitation et la ligne du code source de BraveBot qui a échoué. Il ne contient jamais vos invites, vos fichiers ni vos clés. Vous pouvez le désactiver dans les réglages, sous Général, ou en définissant BRAVEBOT_CRASH_REPORTS=0 dans l'environnement.
ui-crash-reports-notice-short = Si BraveBot plante, il envoie à Brave un rapport au démarrage suivant. Il ne contient jamais vos invites, vos fichiers ni vos clés.
ui-crash-reports-notice-more = Plus…
ui-crash-reports-notice-less = Moins
ui-crash-reports-notice-settings = Ouvrir les réglages
ui-crash-reports-notice-dismiss = Fermer l'avis sur les rapports de plantage
ui-settings-crash-reports = Envoyer les rapports de plantage à Brave
ui-settings-crash-reports-explained = Si BraveBot plante, un rapport avec la version, votre système d'exploitation et la ligne de code source qui a échoué est envoyé au démarrage suivant. Rien n'est envoyé tant que cette option est désactivée.
ui-settings-crash-reports-locked-environment = Désactivé par { $variable } dans l'environnement.
ui-settings-crash-reports-locked-admin = Désactivé par votre administrateur.
ui-settings-crash-reports-locked-incognito = Désactivé dans une session privée, qui ne garde aucun rapport.
ui-settings-crash-reports-unread = Impossible de lire le réglage des rapports de plantage.
ui-settings-crash-reports-unsaved = Impossible d'enregistrer le réglage des rapports de plantage. Réessayez.
ui-settings-tip-of-the-day = Conseil du jour
ui-settings-tip-of-the-day-explained = Afficher un conseil quotidien sur l'écran d'accueil présentant des fonctionnalités utiles.
ui-settings-tip-of-the-day-unread = Impossible de lire le réglage du conseil du jour.
ui-settings-tip-of-the-day-unsaved = Impossible d'enregistrer le réglage du conseil du jour. Réessayez.
ui-tip-of-the-day-label = Conseil du jour
ui-tip-of-the-day-docs = Lire la documentation
ui-tip-of-the-day-previous = Conseil précédent
ui-tip-of-the-day-next = Conseil suivant
ui-tip-of-the-day-turn-off = Désactiver les conseils
ui-folders-heading = Dossiers
ui-folders-about = Dossiers ouverts à côté du projet dans cette conversation. L'agent peut lire et modifier leurs fichiers jusqu'à ce que vous les fermiez.
ui-folders-empty = Seul le projet est ouvert.
ui-context-all-off = Toutes les sections sont désactivées. Utilisez Choisir les sections pour en afficher une.
ui-context-sections = Choisir les sections
ui-context-sections-heading = Sections
ui-folders-add = Ajouter un dossier…
ui-folders-close = Fermer { $name }
ui-folders-close-explained = Fermer { $name } · L'agent ne peut plus y accéder
ui-folders-wait = Attendez la fin du tour
ui-folders-not-added = Le dossier n'a pas pu être ajouté.
ui-folders-not-closed = Le dossier n'a pas pu être fermé.
ui-folders-added = Dossier ajouté
ui-folders-closed = Dossier fermé
ui-project-rules-title = Règles du projet
ui-project-rules-subtitle = Accorder les règles d'autorisation que ce projet propose ?
ui-project-rules-about = Les fichiers de réglages de ce projet proposent ces règles d'autorisation. Une règle accordée répond à sa question à votre place : l'agent fait ce qu'elle couvre sans demander.
ui-project-rules-list = Règles proposées
ui-project-rules-from = de { $file }
ui-project-rules-granted-before = { $count ->
    [one] { $count } règle de ces fichiers a déjà été accordée et le reste :
   *[other] { $count } règles de ces fichiers ont déjà été accordées et le restent :
    }
ui-project-rules-keeping = L'accord est conservé dans { $path } : les prochaines conversations ici ne redemandent pas ces règles. Une règle modifiée depuis est redemandée.
ui-project-rules-this-chat = L'accord ne vaut que pour cette conversation et n'est pas écrit.
ui-project-rules-decline-about = Continuer à demander : chaque action que couvrent ces règles vous est d'abord demandée, comme sans elles.
ui-project-rules-decline = Continuer à demander
ui-project-rules-grant = { $count ->
    [one] Accorder { $count } règle
   *[other] Accorder { $count } règles
    }
ui-project-rules-not-kept = Accordé pour cette conversation seulement : l'accord n'a pas pu être écrit dans { $path }, la prochaine conversation ici redemandera.
ui-project-folder-title = Ouvrir un dossier
ui-project-folder-subtitle = Ouvrir ce dossier à côté du projet ?
ui-project-folder-named = Les réglages de ce projet le nomment
ui-project-folder-open-about = Ouvrez-le, et l'agent peut lire et modifier ses fichiers dans cette conversation, comme avec Ajouter un dossier. Il figure sous Dossiers, où vous pouvez le fermer.
ui-project-folder-decline-about = Ne l'ouvrez pas, et l'agent ne peut pas l'atteindre depuis cette conversation.
ui-project-folder-remaining = { $count ->
    [one] Encore { $count } dossier à demander après celui-ci.
   *[other] Encore { $count } dossiers à demander après celui-ci.
    }
ui-project-folder-open = Ouvrir le dossier
ui-project-folder-decline = Ne pas ouvrir
ui-project-folder-not-opened = { $path } n'a pas été ouvert : { $problem }
ui-project-questions-waiting-trust = Répondez à la question de confiance avant d'envoyer.
ui-project-questions-waiting-rules = Répondez à la question sur les règles de ce projet avant d'envoyer.
ui-project-questions-waiting-folder = Répondez à la question sur un dossier que nomme ce projet avant d'envoyer.
ui-project-questions-stale = Cette question avait déjà reçu une réponse, la vôtre n'a donc pas été utilisée. Ce qui attend maintenant est affiché.
ui-rules-note-granted-summary = { $count ->
    [one] { $count } règle du projet accordée.
   *[other] { $count } règles du projet accordées.
    }
ui-rules-note-granted = Ces règles d'autorisation que proposent les réglages du projet sont accordées, et donc en vigueur :
ui-rules-note-granted-before = accordée auparavant
ui-rules-note-granted-record = L'accord est conservé dans { $path } : les prochaines conversations ici ne les redemandent pas. Une règle que le projet modifie est redemandée.
ui-rules-note-granted-this-chat = Elles ne sont accordées que pour cette conversation.
ui-rules-note-proposed = Ces règles d'autorisation que proposent les réglages du projet n'ont pas été accordées. Une règle d'autorisation répond à une question à votre place : seule une règle que vous accordez, ou une de votre propre fichier de réglages, est en vigueur. On vous demandera encore :
ui-rules-note-directories = Un fichier de réglages nomme ces dossiers, et ils ne sont pas ouverts :
ui-rules-note-refused = Ces dossiers qu'un fichier de réglages nomme ne peuvent pas être ouverts :
ui-rules-note-dropped = Ces clés n'ont pas été lues telles qu'elles sont écrites :
gcloud-not-installed = La CLI Google Cloud (`gcloud`) est introuvable. Installez-la et lancez `gcloud auth application-default login`, ou définissez GOOGLE_API_KEY pour utiliser Google Vertex AI avec une clé.
gcloud-refused = La CLI Google Cloud n'a donné aucun jeton d'accès ({ $detail }). Lancez `gcloud auth application-default login`.
gcloud-no-token = la réponse n'était pas un jeton
gcloud-no-reason = la CLI Google Cloud n'a donné aucune raison
gcloud-login-incomplete = la connexion n'a pas abouti
gcloud-revoke-incomplete = la révocation n'a pas abouti
google-class-refused = Google a refusé la requête
google-class-rate-limited = Google limite les requêtes ; réessayez plus tard
google-class-unavailable = Google est indisponible ; réessayez plus tard
google-class-incomplete = la réponse de Google n'a pas pu être lue
google-class-transport = Google n'a pas pu être joint
google-not-signed-in = pas connecté à Google. Lancez `bravebot auth login google` pour vous connecter
google-ended = la connexion Google a pris fin. Lancez `bravebot auth login google` pour vous reconnecter
google-renewal-failed = la connexion Google n'a pas pu être renouvelée : { $reason }
google-unusable = la connexion Google enregistrée n'a pas pu être lue. Lancez `bravebot auth status google` pour savoir pourquoi
auth-status-google-account-expires = connecté à Google avec la connexion propre à bravebot ; le jeton d'accès expire le { $expires }
auth-status-google-account-nowhere = il n'y a nulle part où garder une connexion Google sur cette machine
auth-status-google-account-none = aucune connexion Google propre à bravebot n'est enregistrée
doctor-gateway-token-google-cloud = aucun requis (la CLI Google Cloud fournit un jeton d'accès)
schedule-usage = schedule accepte add, edit avec un numéro, list, remove, pause, resume et clear avec un numéro, pending avec ou sans numéro, run-now avec un numéro, ou history avec ou sans numéro
schedule-add-usage = schedule add accepte --cron et cinq champs entre guillemets, --prompt et le texte, et peut y ajouter --dir et un répertoire, --scheduler et crontab, launchd ou systemd, --deliver-to et le chemin absolu d'un programme, --quiet, --cap et une limite comme 500k ou "40 credits" entre guillemets avec --per et day, week, month ou year et éventuellement --zone et le nom d'un fuseau horaire, et --accept-edits ou --dangerously-skip-permissions
schedule-add-needs-a-terminal = schedule add se tape dans un terminal, pour qu'une exécution ne puisse pas ajouter une entrée qui s'exécutera de nouveau.
schedule-add-mode-on-the-command-line = une entrée ajoutée ici ne peut que lire. Pour que son exécution puisse écrire, ajoutez-la avec bravebot schedule add en ligne de commande et donnez-y --accept-edits ou --dangerously-skip-permissions.
schedule-command-unclosed-quote = /schedule : un guillemet est ouvert et jamais fermé.
schedule-command-running = Exécution lancée en arrière-plan ; le résultat s'affichera ici à la fin.
schedule-cron-invalid = L'expression cron demande cinq champs composés uniquement de chiffres et de * / , -, chacun dans sa plage et sans pas nul, par exemple "0 9 * * 1-5".
schedule-prompt-invalid = La consigne est vide, trop longue, ou commence par -.
schedule-directory-invalid = Le nom du répertoire contient un saut de ligne.
schedule-destination-invalid = --deliver-to demande le chemin absolu d'un programme qui existe et qui est un fichier, sans caractère de contrôle.
schedule-destination-to = livre à { $path }
schedule-destination-none = ne livre nulle part
schedule-delivery-not-started = la planification { $id } s'est exécutée, mais son résultat n'a pas été livré : { $path } n'a pas pu être lancé.
schedule-delivery-failed = la planification { $id } s'est exécutée, mais son résultat n'a pas été livré : { $path } s'est terminé avec un statut d'échec.
schedule-delivery-timed-out = la planification { $id } s'est exécutée, mais son résultat n'a pas été livré : { $path } tournait encore après { $seconds } secondes et a été arrêté.
schedule-no-store = Il n'y a pas de répertoire d'état où garder l'entrée.
schedule-failed = L'entrée n'a pas pu être écrite.
schedule-install-failed = Le planificateur n'a pas pu être lu ou modifié, donc aucune entrée n'a été ajoutée ni retirée. Une entrée demande le programme crontab, launchctl ou systemctl, selon celui pour lequel elle a été créée.
schedule-job-unwritable = L'expression ne peut pas être écrite pour ce planificateur : elle donne plus d'heures qu'une tâche launchd n'en contient, ou le chemin du programme contient un caractère de contrôle.
schedule-added = Planification { $id } ajoutée.
schedule-edit-usage = schedule edit accepte le numéro d'une entrée, puis --cron et cinq champs entre guillemets, --prompt et le texte, ou les deux, et peut y ajouter --revision et le numéro de la révision où se trouve l'entrée
schedule-edit-needs-a-terminal = schedule edit se tape dans un terminal, pour qu'une exécution ne puisse pas modifier ce qui s'exécutera de nouveau.
schedule-edit-prompt-on-the-command-line = la planification { $id } peut écrire, son texte ne se modifie donc pas ici. Modifiez-le avec bravebot schedule edit en ligne de commande.
schedule-edit-cron-on-the-command-line = l'expression de la planification { $id } ne se modifie pas depuis la fenêtre. Modifiez-la avec bravebot schedule edit en ligne de commande.
schedule-edit-stale = la planification { $id } est à la révision { $current }, pas { $given } ; rien n'a changé.
schedule-edit-running = la planification { $id } est en cours d'exécution, et remplacer sa tâche launchd arrêterait cette exécution. Modifiez l'expression une fois qu'elle est terminée.
schedule-edit-install-failed = Le planificateur n'a pas pu être lu ou modifié ; la planification { $id } reste telle qu'elle était.
schedule-edit-restore-failed = Le planificateur n'a pris ni la nouvelle expression de la planification { $id } ni l'ancienne. Vérifiez le planificateur, puis lancez schedule edit { $id } --cron avec l'expression voulue.
schedule-edited = Planification { $id } modifiée, maintenant à la révision { $revision }.
schedule-flag-revision = révision { $revision }
schedule-limit-read = lit et rapporte seulement : toute écriture est refusée, car personne n'est là pour répondre
schedule-limit-accept-edits = peut écrire des fichiers : les modifications sont acceptées, rien d'autre n'est accepté
schedule-limit-bypass = peut tout faire : toute question reçoit la réponse oui
schedule-none = Aucune planification n'est définie.
schedule-row = { $id }  { $cron }  { $scheduler }  { $directory }  { $limit }  { $prompt }
schedule-missing = La planification { $id } n'existe pas.
schedule-removed = Planification { $id } retirée.
schedule-ran = la planification { $id } s'est exécutée, statut { $status }, session { $session }
schedule-ran-quiet = la planification { $id } s'est exécutée, statut { $status }, session { $session }, silencieuse
schedule-history-none = Aucune exécution planifiée n'est enregistrée.
schedule-history-row = { $id }  { $when }  { $outcome }  statut { $status }  { $duration }  session { $session }  jetons { $tokens }
schedule-state-failing = en échec ({ $count } échecs consécutifs)
schedule-flag-quiet = silencieuse
schedule-skipped-capped = la planification { $id } a dépensé son plafond pour cette période, donc ce déclenchement a été ignoré.
schedule-flag-cap = { $limit } par { $period } en { $zone }, { $left } restants

# The words the phone's apps draw for the states the session presenter gives (LOCALE-9).
# The presenter names each by id in crates/session-presenter/src/messages.rs, and the phone's
# library says them from a table written from here, so a message goes in this file and nowhere else.
phone-composer-label = Message
phone-composer-placeholder = Faisons quelque chose de génial
phone-composer-project = Projet { $name }
phone-control-send = Envoyer
phone-control-cancel = Annuler
phone-control-cancel-hint = Arrête le tour et refuse toute question en attente
phone-note-detached = Cette session est fermée.
phone-note-connection-lost = La connexion a été perdue. Démarrez une nouvelle session pour continuer.
phone-note-fell-out-of-step = Cette session n'est plus synchronisée. Démarrez une nouvelle session pour continuer.
phone-note-answer-trust = Répondez à la question de confiance pour commencer.
phone-note-trust-on-computer = Ce répertoire n'est pas encore approuvé. Répondez à la question sur l'ordinateur où s'exécute l'hôte.
phone-note-watch-only = Ce téléphone peut suivre cette session, mais pas agir dessus.
phone-problem-not-waiting = Cette question n'est plus en attente.
phone-problem-turn-running = Un tour est déjà en cours.
phone-problem-refused = La requête a été refusée ({ $code }).
phone-problem-not-sent = Impossible de l'envoyer : { $detail }
phone-problem-nothing-stopped = Ce tour était déjà terminé : rien n'a donc été arrêté.
phone-problem-failed = Un problème est survenu. Réessayez.
phone-note-stopped = L'ordinateur a arrêté ce téléphone dans cette session. Rien ne peut être envoyé tant que vous ne l'avez pas approuvé là-bas.
phone-problem-stopped = L'ordinateur a arrêté ce téléphone dans la session { $session }. Saisissez approve NOM { $session } sur l'ordinateur, où NOM est le nom de ce téléphone là-bas, puis réessayez.
phone-problem-kept-out = Le chargement d'une page ou une commande sans bac à sable a été approuvé pour un tour dans cette session : l'ordinateur y refuse donc ce téléphone jusqu'à sa fermeture. Approuver ce téléphone sur l'ordinateur n'y change rien.
phone-problem-past-ceiling-at-start = L'ordinateur n'a pas démarré de session là-bas, car elle irait au-delà de ce que vous avez approuvé pour ce téléphone.
phone-stopped-title = Arrêtée par l'ordinateur
phone-stopped-past = Cette session est allée au-delà de ce que vous avez approuvé pour ce téléphone :
phone-stopped-how = Pour que ce téléphone continue, saisissez approve NOM { $session } sur l'ordinateur, où NOM est le nom de ce téléphone là-bas. Cet écran reprend tout seul ensuite.
phone-session-stopped = Arrêtée
phone-went-project-directory = Un autre dossier de projet
phone-went-open-directories = Plus de dossiers ouverts dans la session
phone-went-trusted-paths = Plus de fichiers et de dossiers que vous avez jugés fiables
phone-went-distrusted-paths = Moins de fichiers et de dossiers que vous avez marqués comme non fiables
phone-went-undecided-paths = Un changement dans les fichiers et dossiers sur lesquels vous n'avez pas statué
phone-went-programs = Plus de programmes que vous avez approuvés
phone-went-exposed-files = Plus de fichiers acceptés pour être montrés
phone-went-mcp-servers = Plus de serveurs que l'agent peut utiliser
phone-went-references = Plus de références
phone-went-skill-directories = Plus de dossiers de compétences
phone-went-checkouts = Plus de copies de travail conservées
phone-went-language-servers = Plus de serveurs de langage démarrés
phone-went-standing-answers = Plus d'outils que l'agent peut utiliser sans vous le demander
phone-went-allow-rules = Plus de règles d'autorisation
phone-went-ask-rules = Moins de règles de confirmation
phone-went-deny-rules = Moins de règles d'interdiction
phone-went-sandbox-mode = Un bac à sable moins strict
phone-went-permission-mode = Un mode d'autorisation moins strict
phone-went-reads-outside = Des lectures hors de l'espace de travail
phone-went-automatic-vetting = Un changement de la vérification automatique
phone-went-confined-lines = Des commandes confinées qui démarrent sans demander
phone-went-unknown = Quelque chose que l'ordinateur n'a pas approuvé pour ce téléphone
phone-chat-new-session = Nouvelle session
phone-chat-working = En cours…
phone-chat-omitted = { $count ->
    [one] { $count } élément précédent n'est plus conservé, il n'est donc pas affiché.
   *[other] { $count } éléments précédents ne sont plus conservés, ils ne sont donc pas affichés.
    }
phone-chat-ready-in = Prêt dans { $name }
phone-chat-ready-lede = Demandez une modification, une revue ou une explication. Rien n'est écrit sans votre accord.
phone-chat-suggestions-heading = Essayez l'une de ces idées
phone-chat-suggest-summarise = Résumer ce projet
phone-chat-suggest-find-a-bug = Trouver et corriger un bogue
phone-chat-close = Fermer la session
phone-chat-close-running = Un tour est en cours. Fermer la session l'arrête.
phone-chat-close-keep = La garder ouverte
phone-chat-sessions = Sessions
phone-chat-calls-made = Appels effectués
phone-chat-no-calls = Aucun appel pour l'instant.
phone-chat-acted-last = Dernière action : { $name }
phone-announce-write = Une écriture de fichier attend votre réponse.
phone-announce-run = Une commande attend votre réponse.
phone-announce-fetch = Le chargement d'une page attend votre réponse.
phone-announce-ask = Une question attend votre réponse.
phone-announce-trust = Ce projet a besoin de votre réponse sur la confiance avant de démarrer.
phone-kind-write = Écrire un fichier
phone-kind-run = Exécuter une commande
phone-kind-fetch = Charger une page
phone-kind-ask = Une question
phone-approval-waiting = En attente de votre réponse
phone-approval-approved = Approuvé
phone-approval-rejected = Refusé
phone-approval-answered = Réponse donnée
phone-approval-resolved = Résolu
phone-quarantine-heading = Contenu extérieur non fiable
phone-quarantine-label = Étiquette
phone-quarantine-origin = Origine
phone-quarantine-preview = Aperçu, lignes affichées : { $shown } sur { $lines }
phone-reach-no-model = Aucun modèle ne l'a lu.
phone-reach-not-planner = Le planificateur ne l'a pas lu.
phone-row-withheld = Le contenu extérieur est affiché sur l'ordinateur, pas sur ce téléphone.
phone-unreadable-prompt = Un message n'a pas pu être affiché.
phone-unreadable-narration = Une note n'a pas pu être affichée.
phone-unreadable-quarantined = Un contenu extérieur n'a pas pu être affiché.
phone-unreadable-approval = Une question n'a pas pu être affichée.
phone-unreadable-reply = La réponse n'a pas pu être affichée.
phone-unreadable-error = Un échec n'a pas pu être affiché.
phone-unreadable-activity = Une action n'a pas pu être affichée.
phone-failure-cancelled = Annulé
phone-failure-failed = Le tour a échoué
phone-prompt-attached = Lecture de { $path }
phone-prompt-watch = Veille { $number } sur { $path }
phone-prompt-automatic = Tour automatique · le contenu des fichiers reste soumis aux permissions de lecture habituelles
phone-prompt-consolidation = A reçu la demande de mettre sa mémoire à jour
phone-prompt-vetted = Lecture du fichier vérifié { $reference }
phone-call-running = En cours
phone-call-unfinished = Non terminé
phone-call-done = Terminé
phone-call-failed = Échec
phone-call-from-outside = De l'extérieur
phone-session-needs-setup = À configurer
phone-session-ready = Prête
phone-session-working = En cours
phone-session-needs-answer = Attend votre réponse
phone-session-done = Terminée
phone-session-failed = Échec
phone-session-cancelled = Annulée
phone-session-closed = Fermée
phone-session-answer = À répondre
phone-list-asking = Chargement des sessions…
phone-list-not-kept = Cet hôte ne tient pas de liste de sessions.
phone-list-empty = Aucune session pour l'instant.
phone-list-failed = Impossible de lister les sessions.
phone-list-stale = Impossible d'actualiser les sessions. Voici la dernière liste obtenue.
phone-link-not-paired = Non appairé à un hôte.
phone-link-background = Non connecté tant que l'application est en arrière-plan.
phone-link-connecting = Connexion…
phone-link-connected = Connecté
phone-link-waiting = Hôte injoignable. Nouvelle tentative…
phone-link-waiting-long = L'hôte ne répond plus depuis un moment. Vérifiez qu'il est lancé, puis réessayez.
phone-link-not-the-paired-host = Ce n'est pas l'hôte auquel ce téléphone est appairé.
phone-link-no-longer-accepted = L'hôte n'accepte plus ce téléphone.
phone-link-try-again = Réessayer
phone-link-discard = Abandonner les messages sans réponse
phone-link-open-settings = Ouvrir les réglages
phone-pairing-invitation-label = Invitation de l'ordinateur
phone-pairing-invitation-hint = Saisissez ou collez le lien que l'ordinateur affiche quand vous tapez pair.
phone-pairing-invitation-unreadable = Ceci n'est pas une invitation de l'ordinateur. Copiez le lien entier qu'il affiche.
phone-pairing-host-address = Adresse de l'ordinateur
phone-pairing-host-key = Début de l'empreinte de la clé de l'ordinateur, que l'ordinateur affiche aussi
phone-pairing-pair = Associer
phone-pairing-code-instruction = Saisissez ce code sur l'ordinateur
phone-pairing-waiting = En attente de la saisie du code sur l'ordinateur…
phone-pairing-paired = Associé à l'ordinateur.
phone-pairing-refused = L'ordinateur a refusé l'association. Il en indique la raison là où vous avez tapé pair.
phone-pairing-key-differs = La clé de l'ordinateur n'est pas celle de l'invitation, donc rien ne lui a été envoyé.
phone-pairing-no-secure-lock = Ce téléphone n'a pas de verrouillage d'écran sécurisé. Définissez un code PIN, un schéma ou un mot de passe dans les réglages du téléphone, puis réessayez.
phone-pairing-no-route = Le téléphone n'a trouvé aucune route vers l'ordinateur. Vérifiez que le téléphone et l'ordinateur sont sur le même réseau ou le même tailnet, et que l'adresse de l'invitation est joignable.
phone-pairing-not-accepted = L'ordinateur qui exécute Bravebot n'a pas accepté la connexion. Vérifiez qu'il est lancé avec --listen, que son pare-feu l'autorise (la commande check sur l'ordinateur l'indique) et que le téléphone et l'ordinateur sont sur le même réseau ou le même tailnet.
phone-pairing-closed-before-handshake = L'ordinateur qui exécute Bravebot a mis fin à la connexion avant que le téléphone puisse vérifier sa clé. Vérifiez qu'il est lancé avec --listen, que son pare-feu l'autorise (la commande check sur l'ordinateur l'indique) et que le téléphone et l'ordinateur sont sur le même réseau ou le même tailnet. Un ordinateur redémarré avec une nouvelle clé, ou qui ne connaît plus ce téléphone, met aussi fin à la connexion de cette façon. Tapez alors pair sur l'ordinateur et associez de nouveau ce téléphone avec le lien qu'il affiche.
phone-pairing-workspace-label = Dossier sur l'ordinateur
phone-pairing-workspace-hint = Le dossier que l'ordinateur affiche quand vous tapez pair, dans lequel s'ouvrent les sessions lancées depuis ce téléphone.
phone-pairing-local-network-denied = Bravebot n'est pas autorisé à joindre les appareils du réseau local. Autorisez-le dans les réglages de l'application, puis réessayez.
phone-pairing-key-unavailable = Le téléphone n'a pas pu créer ou utiliser sa clé pour l'ordinateur.
phone-pairing-failed = L'association n'a pas abouti. Réessayez avec une nouvelle invitation.
phone-pairing-replace-question = Ce téléphone est déjà associé à un ordinateur. Une nouvelle association remplace l'ancienne et supprime tout message sans réponse. Associer de nouveau ?
phone-pairing-replace-confirm = Remplacer l'association
phone-pairing-replace-cancel = Garder l'association
phone-not-here-title = Réponse impossible ici
phone-not-here-kind = Type de question
phone-not-here-unreadable = La requête n'a pas pu être lue en entier, elle n'est donc pas proposée à la réponse.
phone-not-here-trust-unreadable = La question de confiance n'a pas pu être lue en entier, elle n'est donc pas proposée à la réponse.
phone-not-here-not-this-device = Cet appareil ne peut pas répondre à ce type de question.
phone-not-here-on-the-computer = Cette question est traitée sur l'ordinateur, elle n'est donc pas proposée ici.
phone-way-cancel = Annulez le tour pour refuser cette question.
phone-way-new-session = Aucun tour n'a démarré, il n'y a donc rien à annuler. Ouvrez le menu et démarrez une nouvelle session.
phone-way-another-device = Cette question est traitée sur un autre appareil.
phone-card-reject = Refuser
phone-card-scroll = Faites défiler pour lire la suite avant d'approuver
phone-card-private-value = Cela contient une valeur que vous avez enregistrée comme privée : la question vous est donc posée.
phone-card-ambient = Atteint un accès que rien ici ne détient
phone-card-ambient-entry = { $authority } : { $named }
phone-card-lent = Demande qu'on lui prête
phone-intent-create = Créer un fichier
phone-intent-overwrite = Remplacer un fichier
phone-intent-edit = Modifier un fichier
phone-intent-remove = Supprimer un fichier
phone-write-path = Chemin
phone-write-effect = Effet
phone-write-effect-existing = Modifie un fichier existant
phone-write-effect-new = Crée un nouveau fichier
phone-write-counts = Lignes ajoutées : { $added }, supprimées : { $removed }
phone-write-counts-approximate = Lignes ajoutées : { $added }, supprimées : { $removed } (approximatif)
phone-write-line-endings = Fins de ligne
phone-write-since-checkout = Ce chemin a été écrit après l'extraction dont cette modification est issue.
phone-write-credentials = Identifiants trouvés dans le texte
phone-write-remark = { $lines ->
    [one] Note, { $lines } ligne
   *[other] Note, { $lines } lignes
    }
phone-write-hidden = { $count ->
    [one] { $count } caractère caché des lignes modifiées est écrit en toutes lettres
   *[other] { $count } caractères cachés des lignes modifiées sont écrits en toutes lettres
    }
phone-change-added = Ajoutée : { $text }
phone-change-removed = Supprimée : { $text }
phone-change-kept = Conservée : { $text }
phone-change-elided = { $count ->
    [one] { $count } ligne inchangée non affichée
   *[other] { $count } lignes inchangées non affichées
    }
phone-untrusted-heading = Contenu non fiable
phone-untrusted-detail = Ce texte vient de l'extérieur et personne ne l'a authentifié. Le relire n'est pas la même chose que relire le travail du modèle lui-même.
phone-approve-write = Approuver l'écriture
phone-run-as-written = Tel qu'écrit
phone-run-plan = Plan
phone-run-programs = { $count ->
    [one] { $count } programme
   *[other] { $count } programmes
    }
phone-run-name = Nom
phone-run-resolves-to = Résolu en
phone-run-not-resolved = N'a pas été résolu en fichier
phone-run-runs = Exécute
phone-run-directory = Répertoire
phone-run-writes = Écrit dans
phone-run-input = Entrée
phone-run-private-data = Cela transmet vos données privées à un programme.
phone-run-protected = Une destination est un chemin protégé.
phone-run-not-confined = Non confiné
phone-run-covers-once = L'approbation ne vaut que pour cette exécution. Elle n'est jamais mémorisée depuis cet appareil.
phone-approve-once = Approuver une fois
phone-fetch-connects-to = Se connecte à
phone-fetch-address = Adresse telle qu'envoyée
phone-fetch-redirected = Redirigé depuis
phone-fetch-caption = Ce qui revient reste séparé du modèle, quelle que soit votre réponse. L'approbation ne vaut que pour cette adresse.
phone-approve-fetch = Approuver le chargement
phone-ask-title = { $count ->
    [one] { $count } question
   *[other] { $count } questions
    }
phone-ask-hint = Choisissez ou saisissez une réponse pour l'envoyer, ou refusez.
phone-ask-type = Saisissez votre réponse
phone-ask-type-own = Ou saisissez votre propre réponse
phone-ask-own-label = Votre propre réponse à : { $header }
phone-ask-decline = Refuser
phone-ask-send = Envoyer les réponses
phone-trust-title = Confiance dans le projet
phone-trust-question = Faites-vous confiance à ce répertoire ?
phone-trust-directory = Répertoire
phone-trust-not-kept = Cette réponse n'est pas conservée. Elle ne vaut que pour cette session.
phone-trust-kept-in = Un oui est conservé dans
phone-trust-kept-explained = Un oui est écrit dans ce fichier et vaut pour les sessions suivantes dans ce répertoire.
phone-trust-yes-explained = Faites-lui confiance et les fichiers ici sont lus normalement : le travail courant avance sans question à chaque modification.
phone-trust-no-explained = Refusez et rien ici n'est approuvé. L'agent travaille toujours sur ces fichiers, mais ne les lit jamais : ils vont à un processeur isolé, et vous voyez chaque modification avant qu'elle soit appliquée.
phone-trust-no = Ne pas faire confiance
phone-trust-yes = Faire confiance à ce répertoire
compare-column-organization = Organisation
compare-organization-met = { $organization } : { $met } des { $runs } exécutions confirmées ont atteint le jalon
compare-recommended = Recommandée : { $organization }, selon la part des exécutions ayant atteint le jalon, puis la durée médiane
compare-no-recommendation = Aucune organisation n'est recommandée : il faut une référence confirmée, deux organisations à comparer et aucune égalité
