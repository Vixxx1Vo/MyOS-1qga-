if [[ -n ${BASH_VERSION:-} && $- == *i* ]]; then
  PS1='\[\e[1;36m\]myos\[\e[0m\] \[\e[1;34m\]\w\[\e[0m\] $ '
fi
