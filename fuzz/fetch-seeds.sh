#!/usr/bin/env bash
# Downloads real-world documents from public test suites into a new directory, one
# subdirectory per fuzz target. They are untrusted: they are only ever read as fuzz
# input. Usage: fetch-seeds.sh <new-dir> [target...]
set -euo pipefail

dest=${1:?usage: fetch-seeds.sh <new-dir> [target...]}
shift
targets=${*:-pdf docx pptx xlsx odf rtf csv feed html}
if [ -e "$dest" ] && [ -n "$(ls -A "$dest")" ]; then
  echo "$dest is not empty" >&2
  exit 1
fi
mkdir -p "$dest/.repos"
dest=$(cd "$dest" && pwd)

# repository, then sparse-checkout patterns
declare -A sources=(
  [pdf]="mozilla/pdf.js /test/pdfs/*.pdf|qpdf/qpdf /qpdf/qtest/qpdf/*.pdf"
  [docx]="apache/poi /test-data/document/*.docx|LibreOffice/core /sw/qa/extras/ooxmlexport/data/*.docx /sw/qa/core/data/ooxml/"
  [pptx]="apache/poi /test-data/slideshow/*.pptx|LibreOffice/core /sd/qa/unit/data/pptx/"
  [xlsx]="apache/poi /test-data/spreadsheet/*.xlsx|tafia/calamine /tests/*.xlsx|LibreOffice/core /sc/qa/unit/data/xlsx/"
  [odf]="tafia/calamine /tests/*.ods|LibreOffice/core /sw/qa/extras/odfimport/data/ /sd/qa/unit/data/odp/ /sc/qa/unit/data/ods/ /sc/qa/unit/data/fods/"
  [rtf]="jgm/pandoc /test/rtf/*.rtf|LibreOffice/core /sw/qa/extras/rtfimport/data/ /sw/qa/core/data/rtf/"
  [csv]="maxogden/csv-spectrum /csvs/|BurntSushi/rust-csv /examples/data/|LibreOffice/core /sc/qa/unit/data/csv/"
  [feed]="kurtmckee/feedparser /tests/"
  [html]="mozilla/readability /test/test-pages/"
)
declare -A extensions=(
  [pdf]="pdf"
  [docx]="docx docm dotx dotm"
  [pptx]="pptx pptm ppsx potx"
  [xlsx]="xlsx xlsm xltx"
  [odf]="odt ott ods ots odp otp fodt fods fodp"
  [rtf]="rtf"
  [csv]="csv tsv tab txt"
  [feed]="xml rss atom rdf"
  [html]="html htm"
)

clone() {
  local directory=$dest/.repos/${1//\//-}
  if [ ! -d "$directory" ]; then
    GIT_TERMINAL_PROMPT=0 git -c core.symlinks=false clone --quiet --depth 1 --filter=blob:none \
      --sparse "https://github.com/$1" "$directory" >&2
    git -C "$directory" sparse-checkout set --no-cone >&2
  fi
  git -C "$directory" sparse-checkout add "$2" >&2
  echo "$directory"
}

for target in $targets; do
  mkdir -p "$dest/$target"
  names=()
  for extension in ${extensions[$target]}; do
    names+=(-o -iname "*.$extension")
  done
  IFS='|' read -ra repositories <<< "${sources[$target]}"
  for source in "${repositories[@]}"; do
    read -ra words <<< "$source"
    for pattern in "${words[@]:1}"; do
      directory=$(clone "${words[0]}" "$pattern")
      path=${pattern#/}
      [[ $path == *'*'* ]] && path=${path%/*}
      find "$directory/$path" -type f -size -1025k \( "${names[@]:1}" \) -print0 |
        while IFS= read -r -d '' file; do
          cp "$file" "$dest/$target/$(sha256sum < "$file" | cut -c1-16)"
        done
    done
  done
  echo "$target: $(find "$dest/$target" -type f | wc -l) files"
done
