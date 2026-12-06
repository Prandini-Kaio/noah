# Compatibilidade com COLMAP

O adaptador do NOAH aceita COLMAP **3.11.x** e **4.3.x**. A família de parâmetros é selecionada pela versão informada pelo próprio executável no início de cada run.

## Parâmetros por versão

| Recurso | COLMAP 3.11.x | COLMAP 4.3.x |
|---|---|---|
| GPU na extração | `SiftExtraction.use_gpu` | `FeatureExtraction.use_gpu` |
| Threads na extração | `SiftExtraction.num_threads` | `FeatureExtraction.num_threads` |
| GPU no matching | `SiftMatching.use_gpu` | `FeatureMatching.use_gpu` |
| Threads no matching | `SiftMatching.num_threads` | `FeatureMatching.num_threads` |
| Máximo de features | `SiftExtraction.max_num_features` | `SiftExtraction.max_num_features` |

## Seleção de GPU

A opção padrão é `--gpu auto`. O NOAH identifica se a build informa suporte CUDA no banner de versão e habilita a GPU para extração e matching quando disponível.

- `--gpu auto`: usa CUDA quando a build do COLMAP informa suporte a CUDA; caso contrário, usa CPU.
- `--gpu cpu`: força CPU na extração e no matching.
- `--gpu cuda`: exige uma build com CUDA e retorna erro claro se ela não estiver disponível.

A etapa PatchMatch Stereo da reconstrução densa requer CUDA. Portanto, o modo denso não é iniciado quando a execução está configurada para CPU. A geração de superfícies a partir da nuvem esparsa continua sendo um fluxo separado.

## Exemplo

```bash
noah reconstruct ./fotos ./runs/objeto \
  --colmap /usr/local/bin/colmap \
  --gpu auto \
  --extraction-threads 4 \
  --matching-threads 2 \
  --max-features 8192
```

Use `--gpu cpu` para uma execução esparsa sem CUDA. Para reconstrução densa, utilize `--gpu auto` ou `--gpu cuda` em uma máquina com driver e runtime CUDA funcionais.

A versão detectada do COLMAP e as opções de recursos são registradas no manifesto do run.
