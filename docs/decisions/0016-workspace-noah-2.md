# ADR 0016 — Workspace NOAH 2.0
Status: Accepted
Data: 2026-12-06

## Contexto

O protótipo visual NOAH 2.0 propõe uma aplicação desktop organizada em torno de
um viewport 3D persistente, navegação por etapas de trabalho, árvore de runs e
objetos, inspetor contextual e controles compactos de viewport.

A aplicação real continua sendo nativa em Rust/egui. O HTML do protótipo contém
dados de demonstração e uma cena Three.js independente; ele não deve substituir
os serviços, modelos, renderer ou contratos já existentes no NOAH.

## Decisão

Adotar a hierarquia visual do protótipo na aplicação nativa:

- Cabeçalho compacto com identidade, workspace, seis módulos e ações globais.
- Módulos: Captura, Reconstrução, Montagem, Inspeção, Medidas e Exportação.
- Painel esquerdo para runs/artefatos e estrutura de objetos/montagens.
- Viewport central como área persistente de trabalho.
- Inspetor direito com abas Objeto, Análise e Ações, dependentes da seleção.
- Controles de câmera e exibição em uma barra flutuante próxima à base do viewport.
- Paletas Arctic Dark e Arctic Light alinhadas ao protótipo.

Os módulos são pontos de entrada para os fluxos existentes, não implementações
paralelas. Captura abre a preparação de fotografias; Reconstrução abre o pipeline;
Montagem e Exportação destacam as ações contextuais; Inspeção seleciona a análise;
Medidas abre as ferramentas de medição já existentes.

## Limites e preservação

- Não introduzir WebView, Tailwind ou Three.js na aplicação desktop.
- Não duplicar serviços de pipeline, edição, alinhamento, medição ou exportação.
- Não remover os diálogos e operações já existentes durante a reorganização.
- A árvore mostra somente runs/artefatos que a aplicação já conhece; não inventar
  histórico ou estados que não estejam persistidos.
- Ações de artefato devem permanecer contextuais e preservar as fontes originais.
- A mudança de layout não altera o formato de sessão nem os formatos de entrada.

## Consequências

A interface passa a apresentar uma hierarquia de trabalho mais previsível, com
menos controles globais concorrentes e operações próximas ao objeto selecionado.
A migração será incremental: cada ferramenta existente será realocada e validada
antes de qualquer remoção de caminhos antigos.
