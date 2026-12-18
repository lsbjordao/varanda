# Varanda 0.2 — Workspaces e terminais

Aplicação experimental para Bash no Linux gráfico. Requer Rust 1.65 ou posterior, tmux (recomendado 3.3+) e Zenity. Sem dependências de crates.

    sudo apt install tmux zenity
    cargo test
    bash verificar.sh
    cargo install --path . --force
    varanda --init
    varanda

## Uso

Abra fora do tmux/Zellij em um terminal com suporte ao mouse. No seletor, escolha Novo workspace, nome curto, pasta inicial e nome do primeiro terminal. Use letras sem acentos, números, hífen ou _ (até 32 caracteres). Evite # e quebras de linha nos caminhos. Instale em caminho sem espaços.

Clique no painel desejado. Na barra superior, use ✎ ao lado do nome ativo para renomear ou ⇄ Trocar para escolher outro terminal e trocar as posições. Arraste as divisórias para redimensionar. O ponteiro de redimensionamento depende do suporte do tmux e do emulador. Abra Menu + ou pressione F12 para criar e organizar terminais. Depois de atualizar o binário, execute `varanda --reload` numa sessão ativa para recarregar a barra. Cada terminal identifica o programa em primeiro plano segundo o tmux. O seletor mostra o último registro, sem argumentos do processo.

- Workspaces desconecta o cliente e volta ao seletor. Os processos continuam. Sair fecha o seletor.
- Fechar terminal encerra aquele painel, inclusive o processo dentro dele. Fechar o último salva e encerra a sessão.
- Encerrar workspace salva a disposição e encerra todos os seus processos, inclusive para outros clientes. Reabrir um workspace salvo cria novos shells. Nenhum comando anterior é reexecutado automaticamente.
- Excluir configuração remove somente a definição de um workspace encerrado. Os históricos locais permanecem e uma nova criação usará outros IDs.
- Selecione um workspace ativo para voltar aos terminais em execução.

## Dados locais

~/.config/varanda/ contém workspaces/*.workspace (layout tmux, identificador por painel, nome, foco, último programa e pasta em formato tabulado), history/*.history (comandos do Bash, um arquivo por ID) e terminal.bash (gerado a cada início). Diretórios 700 e arquivos criados com 600. Histórico em texto simples, sujeito a HISTCONTROL/HISTIGNORE e demais preferências do Bash. Não digite credenciais no comando. Dentro de um aplicativo interativo, a seta para cima pertence ao aplicativo. Evite publicar ou sincronizar esta pasta.

O Varanda salva a configuração ao renomear, trocar posições, soltar uma divisória, concluir ações do menu e retornar ao seletor. Depois de mudar de pasta pelo shell, clique em Workspaces para registrar a pasta antes de reiniciar. O encerramento abrupto pode perder mudanças recentes. O histórico é atualizado a cada prompt. Cada terminal inicia com ~/.bashrc. O workspace usa uma única janela tmux. Crie divisões pelo menu do Varanda para que recebam nome e histórico. Recursos do tmux usados diretamente não são gerenciados.

O servidor varanda-v2 é separado do padrão e do varanda-v1. Não migra sessões antigas. Para diagnóstico: tmux -L varanda-v2 list-sessions. Para retomar manualmente: tmux -L varanda-v2 attach-session -t ICC. Se uma pasta deixou de existir, restaure-a antes de reabrir. Uma restauração interrompida pode deixar uma sessão parcial. Faça cópia das configurações antes de qualquer recuperação manual.

## Validação manual

O script verificar.sh usa um servidor temporário. Depois, valide os cliques com um workspace descartável, dois terminais em diretórios diferentes e comandos echo distintos. Arraste uma divisória, desconecte, retome e verifique os painéis. Encerre pelo menu e reabra. Confira as pastas com pwd e os históricos com a seta para cima. Não use trabalhos reais no primeiro teste.
