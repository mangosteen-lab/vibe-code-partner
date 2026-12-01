# Stories

Famous short stories for work mode's reader, embedded in the executable. All are
public domain, from Project Gutenberg (https://www.gutenberg.org):

- `aesop.txt`: Aesop's Fables, translated by V. S. Vernon Jones (ebook 11339), all 284 fables
- `grimm.txt`: Grimms' Fairy Tales, translated by Edgar Taylor and Marian Edwardes (ebook 2591)
- `andersen.txt`: Andersen's Fairy Tales (ebook 1597)

Tales longer than 3,000 words are left out. To regenerate the files from the ebooks:

    python3 -I tools/extract_stories.py <dir with 11339-0.txt 1597-0.txt 2591-0.txt> stories
