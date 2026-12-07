# ADR 0015 — Revisões densas orientadas e operações independentes de malha
Status: Accepted
Data: 2026-12-06

## Contexto

A limpeza de nuvens persistia apenas XYZ/RGB. Isso era suficiente para a nuvem esparsa, mas removia as normais e os atributos do PLY denso produzido pelo COLMAP. O Poisson precisa dessas normais orientadas; portanto, não era correto reconstruir uma superfície a partir do PLY simplificado da interface.

Além disso, a solidificação estava acoplada ao caminho de geração da superfície Poisson. Uma malha triangular já existente não podia ser processada de forma independente.

A interface repetia ações entre toolbar, inspetor, estrutura lateral e janela de pipeline, tornando pouco claro qual ação atuava sobre qual origem.

## Decisão

1. Revisões densas continuam usando a nuvem XYZ/RGB para edição e visualização, mas também armazenam:
   - `oriented-original.ply`: PLY orientado completo da origem;
   - `oriented-cloud.ply`: registros originais selecionados, sem reescrever normais ou atributos;
   - hashes dos dois arquivos no manifesto da revisão.
2. A filtragem orientada preserva os registros binários do PLY COLMAP byte a byte. A primeira implementação aceita PLY orientado `binary_little_endian`, sem faces.
3. Uma revisão densa registra a origem como `dense_run`; revisões subsequentes apontam para a revisão pai e compõem os índices até o PLY denso original.
4. A geração Poisson a partir de revisão densa cria um novo run derivado, valida a origem e seus hashes, reaproveita o snapshot de imagens e não exige IDs do modelo sparse. O run pai e a revisão permanecem intactos.
5. A solidificação de OBJ é uma operação independente: lê uma malha existente, valida topologia, cria uma pasta de saída nova com `solid.obj` e `solid.metadata.json`, sem invocar COLMAP nem alterar a malha de entrada.
6. Ações sobre geometria ficam no inspetor contextual. A toolbar fica reservada a navegação/exibição; a estrutura lateral não duplica as etapas da janela de reconstrução.

## Alternativas consideradas

- Recalcular normais a partir de XYZ: rejeitada porque mudaria os dados de entrada do Poisson e exigiria uma política de orientação própria.
- Usar somente o PLY simplificado da interface: rejeitada porque perde normais e atributos necessários.
- Reexecutar PatchMatch e fusion após cada limpeza: rejeitada porque ignora o objetivo de reutilizar o artefato denso editado.
- Manter solidificação acoplada ao Poisson: rejeitada porque impede operar sobre OBJ já existente.
- Manter ações em toolbar e inspetor: rejeitada por duplicação e ambiguidade contextual.

## Consequências e trade-offs

- Revisões densas ocupam mais espaço: preservam a origem orientada e uma cópia filtrada.
- A primeira versão de filtragem orientada exige PLY binário little-endian; formatos incompatíveis são recusados explicitamente.
- A malha solidificada é uma malha triangular fechada segundo os testes topológicos disponíveis. Isso não comprova que superfícies ocultas foram capturadas, nem que o resultado é um sólido CAD ou metrologicamente validado.
- Runs derivados são independentes e rastreáveis; não sobrescrevem runs anteriores.
- Ações de processamento ficam no inspetor; a janela de reconstrução permanece dedicada a captura, execução e resultados.

## Como validar

- Testar filtragem de PLY orientado e confirmar preservação de XYZ, normais, densidade e RGB.
- Criar duas revisões densas encadeadas e verificar composição de índices até o run original.
- Executar Poisson a partir de revisão densa, confirmar `exports/mesh.obj`, metadados e eventual `exports/solid.obj`; confirmar que o pai não mudou.
- Solidificar um OBJ aberto e confirmar saída watertight, metadados e preservação do OBJ original.
- Executar `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` e `cargo test --workspace`.
