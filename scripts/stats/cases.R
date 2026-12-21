values <- unlist(lapply(1:100,function(k){
i=0:(k+3)
x=(i*13+k)%%31
y=(i*i+7*k*i+3)%%43/7
fit=lm(y~x)
c(mean(y),median(y),sd(y),var(y),quantile(y,k/100),cor(x,y),coef(fit),predict(fit,data.frame(x=10)))
}))
cat(sprintf("%.17g", values), sep="\n")
