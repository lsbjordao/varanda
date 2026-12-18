# Executado exclusivamente nos shells interativos do Varanda.
_varanda_history=$HISTFILE
if [[ -r "$HOME/.bashrc" ]]; then source "$HOME/.bashrc"; fi
HISTFILE=$_varanda_history
unset _varanda_history
shopt -s histappend
if [[ $(declare -p PROMPT_COMMAND 2>/dev/null) == "declare -a"* ]]; then
    PROMPT_COMMAND+=('history -a')
else
    PROMPT_COMMAND="history -a"${PROMPT_COMMAND:+$'\n'"${PROMPT_COMMAND}"}
fi
